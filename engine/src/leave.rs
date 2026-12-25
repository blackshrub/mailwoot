//! How a mail says that its reader can leave the list it was sent to: the headers of RFC 2369 and RFC 8058.
use crate::compose::{Letter, mailto};
use crate::face::{host, is_outside};

#[derive(Clone, Debug, PartialEq)]
pub enum Leave {
    /// The sender takes one call to this address as the wish to leave, without a page to look at.
    Call(String),
    /// A mail to this address, with this subject and this text.
    Mail { to: String, subject: String, text: String },
    /// A page where the person has to do the rest.
    Page(String),
}

/// What is kept of the two headers. Empty when the mail has none.
pub fn kept(list: &str, post: &str) -> String {
    let list: String = list.split_whitespace().collect();
    if list.is_empty() { list } else { format!("{}{list}", if post.to_ascii_lowercase().replace(' ', "").contains("list-unsubscribe=one-click") { "1" } else { "0" }) }
}

/// The ways that these headers offer. The one that leaves the least to the person comes first, and the next one is for when it fails.
pub fn ways(kept: &str) -> Vec<Leave> {
    let Some((one, list)) = kept.split_at_checked(1) else { return vec![] };
    let named: Vec<&str> = list.split('<').filter_map(|way| Some(way.split_once('>')?.0)).collect();
    let web = |starts: &[&str]| named.iter().find(|way| starts.iter().any(|start| way.get(..start.len()).is_some_and(|own| own.eq_ignore_ascii_case(start)))).copied();
    let mut ways = vec![];
    if one == "1" {
        ways.extend(web(&["https://"]).filter(|url| is_outside(host(url))).map(|url| Leave::Call(url.into())));
    }
    if let Some(url) = web(&["mailto:"]) {
        let (Letter { to, subject, .. }, text) = mailto(url);
        if crate::compose::is_address(&to) {
            let or = |text: String| if text.is_empty() { "unsubscribe".into() } else { text };
            ways.push(Leave::Mail { to, subject: or(subject), text: or(text) });
        }
    }
    ways.extend(web(&["https://", "http://"]).map(|url| Leave::Page(url.into())));
    ways
}

/// The mail that asks to be taken off the list.
pub fn letter(from: String, to: String, subject: String, text: &str) -> Letter {
    Letter { from, to, subject, html: crate::message::to_html(text), ..Letter::default() }
}

/// How far the wish to leave one sender is.
#[derive(Clone, Debug, PartialEq)]
pub enum Stage {
    /// Others are asked before it, or this Mac is offline.
    Waits,
    /// Their server has been asked and has not answered yet.
    Asks,
    /// The page where they take it is being filled in.
    Reads,
    /// They took it. With `true` a mail asked them, and nobody answers that.
    Left(bool),
    /// Only the person can do the rest, at this address. With `true` it has been opened.
    Page(String, bool),
    Failed(Why),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// No answer, or no way to their server.
    Silent,
    /// Their server answered with this number of HTTP, which is no yes.
    Refused(u16),
}

/// What came of one way.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    Took,
    Not(Why),
}

/// One account that leaves one sender.
#[derive(Clone, Debug)]
pub struct Wish {
    /// The address of the sender in small letters, and the account that its mail came to.
    pub who: String,
    pub account: u16,
    /// The mail that says how to leave.
    pub mail: u32,
    pub name: String,
    pub stage: Stage,
    /// What has not been tried yet.
    ways: Vec<Leave>,
    /// Under these numbers it was asked.
    asked: Vec<u64>,
    round: u32,
}

impl Wish {
    fn is_over(&self) -> bool {
        !matches!(self.stage, Stage::Waits | Stage::Asks | Stage::Reads)
    }
}

/// How far a round is, counted in senders.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Round {
    pub all: usize,
    pub over: usize,
    pub waits: usize,
    pub left: usize,
    /// So many of these were asked by mail.
    pub mailed: usize,
    /// Those that only the person can finish, and those that did not take it.
    pub pages: usize,
    pub failed: usize,
}

/// So many senders are asked at the same time, and so many pages are open at the same time.
const MOST: usize = 8;
const PAGES: usize = 2;

/// The senders that are being left, each with the ways that are still open. It only keeps the books: who uses it does the asking.
#[derive(Default)]
pub struct Queue {
    all: Vec<Wish>,
    round: u32,
    last: u64,
}

impl Queue {
    /// Puts a sender at the end. One that is on its way already stays as it is.
    pub fn add(&mut self, who: String, account: u16, mail: u32, name: String, ways: Vec<Leave>) {
        if ways.is_empty() || self.all.iter().any(|one| one.who == who && one.account == account && !one.is_over()) {
            return;
        }
        if !self.is_busy() {
            self.round += 1;
        }
        self.all.retain(|one| one.who != who || one.account != account);
        self.all.push(Wish { who, account, mail, name, stage: Stage::Waits, ways, asked: vec![], round: self.round });
    }

    /// What is to be done now, each under its own number.
    pub fn due(&mut self) -> Vec<(u64, Wish, Leave)> {
        let count = |all: &[Wish], stages: &[Stage]| all.iter().filter(|one| stages.contains(&one.stage)).count();
        let (mut busy, mut pages) = (count(&self.all, &[Stage::Asks, Stage::Reads]), count(&self.all, &[Stage::Reads]));
        let mut now = vec![];
        for one in self.all.iter_mut().filter(|one| one.stage == Stage::Waits) {
            let is_page = matches!(one.ways.first(), Some(Leave::Page(_)));
            if busy >= MOST || is_page && pages >= PAGES {
                continue;
            }
            let way = one.ways.remove(0);
            one.stage = if is_page { Stage::Reads } else { Stage::Asks };
            (busy, pages, self.last) = (busy + 1, pages + usize::from(is_page), self.last + 1);
            one.asked.push(self.last);
            now.push((self.last, one.clone(), way));
        }
        now
    }

    /// The answer to this number. A yes counts also when it comes late. Gives the wish that came true by this.
    pub fn heard(&mut self, number: u64, way: &Leave, heard: Heard) -> Option<Wish> {
        let one = self.all.iter_mut().find(|one| one.asked.contains(&number))?;
        if matches!(one.stage, Stage::Left(_)) {
            return None;
        }
        match heard {
            Heard::Took => {
                one.stage = Stage::Left(matches!(way, Leave::Mail { .. }));
                return Some(one.clone());
            }
            // Another way is being tried by now.
            Heard::Not(_) if one.asked.last() != Some(&number) || one.is_over() => {}
            Heard::Not(why) => {
                one.stage = match way {
                    _ if !one.ways.is_empty() => Stage::Waits,
                    Leave::Page(url) => Stage::Page(url.clone(), false),
                    _ => Stage::Failed(why),
                }
            }
        }
        None
    }

    /// Takes back what nobody has been asked yet.
    pub fn stop(&mut self) {
        self.all.retain(|one| one.stage != Stage::Waits || !one.asked.is_empty());
    }

    /// The person opened the page of this sender, or finished there.
    pub fn opened(&mut self, who: &str, account: Option<u16>) {
        for one in self.all.iter_mut().filter(|one| one.who == who && account.is_none_or(|account| account == one.account)) {
            if let Stage::Page(_, opened) = &mut one.stage {
                *opened = true;
            }
        }
    }

    pub fn finished(&mut self, who: &str, account: Option<u16>) -> Vec<Wish> {
        let fits = |one: &&mut Wish| one.who == who && account.is_none_or(|account| account == one.account) && matches!(one.stage, Stage::Page(..));
        self.all.iter_mut().filter(fits).map(|one| {
            one.stage = Stage::Left(false);
            one.clone()
        }).collect()
    }

    /// How far leaving this sender is, for one account or for all. What still moves counts before what is over, and what needs the person before
    /// what is done.
    pub fn stage(&self, who: &str, account: Option<u16>) -> Option<Stage> {
        let rank = |stage: &Stage| match stage {
            Stage::Asks | Stage::Reads => 0,
            Stage::Waits => 1,
            Stage::Failed(_) => 2,
            Stage::Page(..) => 3,
            Stage::Left(_) => 4,
        };
        let own = |one: &&Wish| one.who == who && account.is_none_or(|account| account == one.account);
        self.all.iter().filter(own).map(|one| &one.stage).min_by_key(|stage| rank(stage)).cloned()
    }

    /// Whether the sender of this mail took it.
    pub fn took(&self, mail: u32) -> bool {
        self.all.iter().any(|one| one.mail == mail && matches!(one.stage, Stage::Left(_)))
    }

    /// What was wished of this sender.
    pub fn wish(&self, who: &str) -> Option<&Wish> {
        self.all.iter().find(|one| one.who == who)
    }

    pub fn is_busy(&self) -> bool {
        self.all.iter().any(|one| !one.is_over())
    }

    /// The senders of the last round.
    pub fn of_round(&self) -> Vec<(&str, Stage)> {
        let mut senders: Vec<&str> = vec![];
        for one in self.all.iter().filter(|one| one.round == self.round) {
            if !senders.contains(&&*one.who) {
                senders.push(&one.who);
            }
        }
        senders.into_iter().filter_map(|who| Some((who, self.stage(who, None)?))).collect()
    }

    pub fn round(&self) -> Round {
        let mut round = Round::default();
        for (_, stage) in self.of_round() {
            round.all += 1;
            match stage {
                Stage::Waits => round.waits += 1,
                Stage::Asks | Stage::Reads => {}
                Stage::Left(mailed) => (round.left, round.mailed) = (round.left + 1, round.mailed + usize::from(mailed)),
                Stage::Page(..) => round.pages += 1,
                Stage::Failed(_) => round.failed += 1,
            }
        }
        round.over = round.left + round.pages + round.failed;
        round
    }

    /// Keeps only what still moves or needs the person.
    pub fn tidy(&mut self) {
        self.all.retain(|one| !matches!(one.stage, Stage::Left(_)));
    }

    pub fn forget_one(&mut self, who: &str) {
        self.all.retain(|one| one.who != who || !one.is_over());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_best_way_out() {
        let both = "<mailto:out@list.example?subject=Leave%20me&body=a%26b>,\r\n <https://list.example/u?a=1>";
        let page = |url: &str| Leave::Page(url.into());
        let mail = Leave::Mail { to: "out@list.example".into(), subject: "Leave me".into(), text: "a&b".into() };
        // A sender whose server refuses the call still gets the mail, and after that the person gets the page.
        assert_eq!(ways(&kept(both, "List-Unsubscribe=One-Click")), [Leave::Call("https://list.example/u?a=1".into()), mail.clone(), page("https://list.example/u?a=1")]);
        assert_eq!(ways(&kept(both, "")), [mail, page("https://list.example/u?a=1")]);
        // Without a safe line one call is not allowed.
        assert_eq!(ways(&kept("<http://list.example/u>", "List-Unsubscribe=One-Click")), [page("http://list.example/u")]);
        for none in ["", "nothing", "<javascript:alert(1)>", "<mailto:>", "<mailto:a@b.example,c@d.example>"] {
            assert_eq!(ways(&kept(none, "")), [], "{none}");
        }
    }

    fn queue(count: u32, ways: &[Leave]) -> Queue {
        let mut queue = Queue::default();
        (0..count).for_each(|n| queue.add(format!("{n}@list.example"), 1, n, format!("List {n}"), ways.to_vec()));
        queue
    }

    const SILENT: Heard = Heard::Not(Why::Silent);

    #[test]
    fn asks_a_few_at_a_time_and_tries_every_way() {
        let (call, mail) = (Leave::Call("https://list.example/u".into()), Leave::Mail { to: "out@list.example".into(), subject: "x".into(), text: "x".into() });
        let page = Leave::Page("https://list.example/p".into());
        let mut queue = queue(20, &[call.clone(), mail.clone()]);
        let first = queue.due();
        assert_eq!((first.len(), queue.due().len()), (MOST, 0));
        assert_eq!(queue.round(), Round { all: 20, waits: 20 - MOST, ..Round::default() });
        // The next way of one that failed comes before those that nobody has been asked yet.
        assert_eq!(queue.heard(first[0].0, &call, SILENT).map(|one| one.mail), None);
        let second = queue.due();
        assert_eq!((second.len(), second[0].1.mail, &second[0].2), (1, 0, &mail));
        assert_eq!(queue.heard(second[0].0, &mail, Heard::Took).map(|one| one.mail), Some(0));
        assert_eq!(queue.stage("0@list.example", None), Some(Stage::Left(true)));
        // Its server says yes after all, and the person hears it only once.
        assert_eq!(queue.heard(first[0].0, &call, Heard::Took).map(|one| one.mail), None);
        // What nobody has been asked yet can be taken back.
        queue.stop();
        assert_eq!(queue.round(), Round { all: MOST, over: 1, left: 1, mailed: 1, ..Round::default() });
        first[1..].iter().for_each(|(number, ..)| _ = queue.heard(*number, &call, Heard::Took));
        assert!(!queue.is_busy() && queue.round().left == MOST);

        // Another round counts by itself, and only two pages are open at a time.
        (0..5).for_each(|n| queue.add(format!("p{n}@list.example"), 1, n, String::new(), vec![page.clone()]));
        let now = queue.due();
        assert_eq!((now.len(), queue.round().all), (PAGES, 5));
        queue.heard(now[0].0, &page, Heard::Not(Why::Refused(0)));
        assert_eq!(queue.stage("p0@list.example", Some(1)), Some(Stage::Page("https://list.example/p".into(), false)));
        queue.opened("p0@list.example", None);
        assert_eq!(queue.stage("p0@list.example", None), Some(Stage::Page("https://list.example/p".into(), true)));
        assert_eq!((queue.finished("p0@list.example", None).len(), queue.finished("p0@list.example", None).len()), (1, 0));
    }

    #[test]
    fn a_late_yes_ends_the_other_ways_and_a_late_no_does_not() {
        let (call, page) = (Leave::Call("https://list.example/u".into()), Leave::Page("https://list.example/p".into()));
        let mut queue = queue(1, &[call.clone(), page.clone()]);
        let first = queue.due().remove(0).0;
        queue.heard(first, &call, SILENT);
        let second = queue.due().remove(0).0;
        assert_eq!(queue.stage("0@list.example", None), Some(Stage::Reads));
        queue.heard(first, &call, Heard::Not(Why::Refused(500)));
        assert_eq!(queue.stage("0@list.example", None), Some(Stage::Reads));
        assert!(queue.heard(first, &call, Heard::Took).is_some());
        assert!(queue.heard(second, &page, SILENT).is_none());
        assert_eq!(queue.stage("0@list.example", None), Some(Stage::Left(false)));
        // A sender with one account left and one that is not says what is missing.
        queue.add("0@list.example".into(), 2, 9, String::new(), vec![call.clone()]);
        let other = queue.due().remove(0).0;
        queue.heard(other, &call, Heard::Not(Why::Refused(404)));
        assert_eq!(queue.stage("0@list.example", None), Some(Stage::Failed(Why::Refused(404))));
        assert_eq!(queue.stage("0@list.example", Some(1)), Some(Stage::Left(false)));
        assert!(queue.took(0) && !queue.took(9));
        // What came true needs nobody any more, and what did not stays until the person decides.
        queue.tidy();
        assert_eq!((queue.stage("0@list.example", None), queue.round().failed), (Some(Stage::Failed(Why::Refused(404))), 1));
        queue.forget_one("0@list.example");
        assert_eq!((queue.stage("0@list.example", None), queue.round()), (None, Round::default()));
    }
}
