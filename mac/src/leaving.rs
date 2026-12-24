//! Tells senders that the person leaves their lists: who is asked now, what they said, and what is shown about it. Every press shows in the next
//! frame, because nothing here waits: the books are in `engine::leave::Queue`, and the answers come when they come.
use std::cell::{Cell, RefCell};

use engine::leave::{self, Heard, Leave, Queue, Round, Stage, Why, Wish};
use engine::place::Folder;
use engine::sync::Reply;
use engine::when;
use engine::worker::{Event, Paper};

use crate::mails::Place;
use crate::{composer, deed, later, reader, settings, subs, toast, with_mails, with_window};

/// So long a server may think, in milliseconds, before the next way is tried. A yes that comes later still counts.
const PATIENT: u64 = 12_000;

thread_local! {
    static QUEUE: RefCell<Queue> = RefCell::default();
    /// The last round is over, and that has been told.
    static TOLD: Cell<bool> = const { Cell::new(true) };
    /// The person has seen on the page what came of it.
    static SEEN: Cell<bool> = const { Cell::new(true) };
}

/// How far leaving this sender is, for one account or for all.
pub fn stage(who: &str, account: Option<u16>) -> Option<Stage> {
    QUEUE.with_borrow(|queue| queue.stage(who, account))
}

/// Whether the senders of all these mails took it.
pub fn took(mails: &[u32]) -> bool {
    QUEUE.with_borrow(|queue| mails.iter().all(|mail| queue.took(*mail)))
}

fn is_busy() -> bool {
    QUEUE.with_borrow(Queue::is_busy)
}

/// How far several senders are, and whether they are through. One alone says that where it was pressed.
pub fn news() -> Option<(Round, bool)> {
    let (round, busy) = QUEUE.with_borrow(|queue| (queue.round(), queue.is_busy()));
    (round.all > 1 && (busy || !SEEN.get())).then_some((round, !busy))
}

/// The person has seen what came of it. What still needs them stays.
pub fn seen() {
    if !is_busy() {
        SEEN.set(true);
        QUEUE.with_borrow_mut(Queue::tidy);
    }
}

/// The senders of the last round that took it.
pub fn left() -> Vec<String> {
    QUEUE.with_borrow(|queue| queue.of_round().into_iter().filter(|(_, stage)| matches!(stage, Stage::Left(_))).map(|(who, _)| who.to_string()).collect())
}

/// Asks once before several senders are told, because nobody can take it back. `fakes` says how many are left out because they seem to be false.
pub fn ask_first(count: usize, fakes: usize, go: impl Fn() + 'static) {
    if count == 1 && fakes == 0 {
        return go();
    }
    let rest = match fakes {
        0 => "",
        1 => " One that looks fake is left out, because it would learn that somebody reads this address. It stays selected, so that you can block it.",
        _ => " Those that look fake are left out, because they would learn that somebody reads this address. They stay selected, so that you can block them.",
    };
    crate::ask(&format!("Unsubscribe from {}?", many(count)), &format!("Each one is asked to take you off its list. This cannot be undone.{rest}"), &["Unsubscribe".into()], move |_| go());
}

/// Tells whoever sent these mails, each in the way that the mail asks for, so theirs stops in every program and not only in this one.
pub fn start(mails: &[u32]) {
    with_mails(|own| {
        for mail in mails {
            let (Some((name, address)), Some((account, ..))) = (own.sender(*mail), own.about(*mail)) else { continue };
            let name = if name.is_empty() { address.clone() } else { name };
            QUEUE.with_borrow_mut(|queue| queue.add(address.to_lowercase(), account, *mail, name, own.leave(*mail)));
        }
    });
    if !is_busy() {
        return;
    }
    TOLD.set(false);
    SEEN.set(false);
    let one = QUEUE.with_borrow(|queue| queue.of_round().len()) == 1;
    if one && !subs::is_shown() && let Some(name) = mails.first().and_then(|mail| name_of(*mail)) {
        let words = if crate::is_offline() { format!("This Mac is offline. {name} is asked as soon as it is online again.") } else { format!("Asking {name} to take you off their list\u{2026}") };
        toast::wait(&words, 60.0);
    }
    go();
}

fn name_of(mail: u32) -> Option<String> {
    let mut who = None;
    with_mails(|own| who = own.sender(mail));
    who.map(|(name, address)| if name.is_empty() { address } else { name })
}

/// Asks whoever is next. Also when this Mac is online again.
pub fn go() {
    if !crate::is_offline() {
        let now = QUEUE.with_borrow_mut(Queue::due);
        now.into_iter().for_each(|(number, wish, way)| ask(number, wish, way));
    }
    show();
    if !is_busy() && !TOLD.replace(true) {
        over();
    }
}

fn ask(number: u64, wish: Wish, way: Leave) {
    match way.clone() {
        Leave::Call(url) => {
            let asked = way.clone();
            let done = move |reply| {
                let said = match reply {
                    Reply::Answer(200..300, _) => Heard::Took,
                    Reply::Answer(code, _) => Heard::Not(Why::Refused(code)),
                    Reply::Unsent | Reply::Lost => Heard::Not(Why::Silent),
                };
                dispatch2::DispatchQueue::main().exec_async(move || hear(number, &asked, said));
            };
            with_mails(|own| own.tell(Event::Leave(url, Box::new(done))));
            later(PATIENT, move || hear(number, &way, Heard::Not(Why::Silent)));
        }
        Leave::Mail { to, subject, text } => {
            let own = address(wish.account);
            let marker = composer::marker(&own);
            let raw = leave::letter(own, to, subject, &text).raw(&marker, when::now());
            with_mails(|mails| mails.tell(Event::Write(Paper { account: wish.account, marker, raw, thread: None, old: false, from: None, remind: 0 }, Some(i64::from(when::now()) * 1000))));
            // The outbox keeps it from here on, also without a network. The rest of this round comes first.
            later(0, move || hear(number, &way, Heard::Took));
        }
        Leave::Page(url) => crate::visit::start(&url, address(wish.account), move |left| hear(number, &way, if left { Heard::Took } else { Heard::Not(Why::Silent) })),
    }
}

fn address(account: u16) -> String {
    let mut own = String::new();
    with_mails(|mails| own = mails.accounts.borrow().iter().find(|own| own.id == account).map(|own| own.address.clone()).unwrap_or_default());
    own
}

fn hear(number: u64, way: &Leave, heard: Heard) {
    if let Some(wish) = QUEUE.with_borrow_mut(|queue| queue.heard(number, way, heard)) {
        keep(&[wish]);
    }
    go();
}

/// Keeps that these senders were asked to stop, so that the person can see whether they did.
fn keep(wishes: &[Wish]) {
    let left: Vec<_> = wishes.iter().map(|wish| (wish.who.clone(), address(wish.account), when::now())).collect();
    settings::change(|settings| {
        settings.left.retain(|(who, own, _)| !left.iter().any(|(one, to, _)| one == who && to == own));
        settings.left.extend(left);
    });
}

/// Every place that says how far it is.
fn show() {
    reader::all().iter().for_each(|reader| reader.paper.leaves());
    subs::moved();
}

/// Nobody else is asked. Whoever has been asked already may still say yes.
pub fn stop() {
    QUEUE.with_borrow_mut(Queue::stop);
    go();
}

/// Opens the page of this sender in the browser, for what only the person can do.
pub fn open(who: &str, account: Option<u16>) {
    let Some(Stage::Page(url, _)) = stage(who, account) else { return };
    if crate::paper::open_page(&url) {
        QUEUE.with_borrow_mut(|queue| queue.opened(who, account));
        show();
    } else {
        crate::say("This page could not be opened", "The address that the sender gave leads nowhere. You can block them instead.", None);
    }
}

/// The person did it there.
pub fn finish(who: &str, account: Option<u16>) {
    keep(&QUEUE.with_borrow_mut(|queue| queue.finished(who, account)));
    show();
    subs::renew();
}

pub fn many(count: usize) -> String {
    if count == 1 { "1 sender".into() } else { format!("{} senders", crate::grouped(count as u64)) }
}

/// What came of a round, and what else there is to say about it.
pub fn summary(round: Round) -> (String, String) {
    let rest = round.pages + round.failed;
    let first = if round.left > 0 { format!("Unsubscribed from {}", many(round.left)) } else { format!("You are still subscribed to {}", many(rest)) };
    let mut more = vec![];
    if round.left > 0 && rest > 0 {
        more.push(if rest == 1 { "1 still needs you.".into() } else { format!("{rest} still need you.") });
    }
    if round.mailed > 0 {
        more.push(if round.mailed == 1 { "1 was asked by mail.".into() } else { format!("{} were asked by mail.", round.mailed) });
    }
    if more.is_empty() {
        more.push(if round.left > 0 { "The last mail can take two weeks." } else { "Each one says below what helps." }.into());
    }
    (first, more.join(" "))
}

/// Tells how it ended where the person is now.
fn over() {
    subs::renew();
    let (round, senders) = QUEUE.with_borrow(|queue| (queue.round(), queue.of_round().into_iter().map(|(who, stage)| (who.to_string(), stage)).collect::<Vec<_>>()));
    let (first, rest) = summary(round);
    if subs::is_shown() {
        return with_window(|w| if round.all > 0 { toast::speak(&w.list, &format!("{first}. {rest}")) });
    }
    let [(who, stage)] = &senders[..] else {
        let needs = round.pages + round.failed > 0;
        let show = move || {
            subs::want(if needs { subs::Tab::Needs } else { subs::Tab::Gone });
            with_window(|w| w.places.choose(Place { account: None, folder: Folder::Subscriptions }));
        };
        return if round.all > 0 { toast::show(&if needs { format!("{first}. {rest}") } else { first }, Some(("Show", Box::new(show))), 12.0) } else { toast::hide() };
    };
    let who = who.clone();
    let (mail, name) = QUEUE.with_borrow(|queue| queue.wish(&who).map(|wish| (wish.mail, wish.name.clone()))).unwrap_or_default();
    match stage {
        Stage::Left(false) => toast::show(&format!("Unsubscribed from {name}"), None, 5.0),
        Stage::Left(true) => toast::show(&format!("Asked {name} by mail to take you off their list"), None, 5.0),
        Stage::Page(..) => toast::show(&format!("{name} takes it only on their own page"), Some(("Open Page", Box::new(move || open(&who, None)))), 15.0),
        Stage::Failed(why) => {
            toast::hide();
            QUEUE.with_borrow_mut(|queue| queue.forget_one(&who));
            show();
            crate::ask(&format!("You are still subscribed to {name}"), &format!("{} You can also block them, and their mail goes to Trash.", said(*why)), &["Try Again".into(), "Block\u{2026}".into()], move |n| {
                // The first question has to be gone before the next one can come.
                dispatch2::DispatchQueue::main().exec_async(move || if n == 0 { start(&[mail]) } else { deed::block(mail) });
            });
        }
        _ => {}
    }
}

pub fn said(why: Why) -> String {
    match why {
        Why::Silent => "Their server did not answer.".into(),
        Why::Refused(code) => format!("Their server said no (error {code})."),
    }
}
