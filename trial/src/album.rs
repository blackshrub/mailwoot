//! The mailbox in the pictures of the README and of mailwoot.com: a small studio for menus and labels, whose mail was written by hand for this.
//! `trial serve <port> 3 0 album` offers it. The photos are in the public domain, and NOTICE says where they come from.
use std::collections::HashMap;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use engine::compose::{File, Letter, kind_of};
use engine::invite::in_greenwich;

use crate::gmail::{Gmail, Random};
use crate::serve::{Account, PAGES, Server};

/// The accounts in the order of their keys, so that `key-0` is the first.
const ACCOUNTS: [&str; 3] = ["ana@studionorte.example", "ana.reyes@mail.example", "orders@studionorte.example"];
const ANA: [&str; 3] = ["Ana Reyes <ana@studionorte.example>", "Ana Reyes <ana.reyes@mail.example>", "Studio Norte <orders@studionorte.example>"];

/// Dishes, for the mail of a photographer and for a newsletter about cooking.
const PHOTOS: &[&[u8]] = &[
    include_bytes!("../files/photos/01.jpg"),
    include_bytes!("../files/photos/02.jpg"),
    include_bytes!("../files/photos/03.jpg"),
    include_bytes!("../files/photos/04.jpg"),
    include_bytes!("../files/photos/05.jpg"),
    include_bytes!("../files/photos/06.jpg"),
    include_bytes!("../files/photos/07.jpg"),
    include_bytes!("../files/photos/08.jpg"),
    include_bytes!("../files/photos/09.jpg"),
    include_bytes!("../files/photos/10.jpg"),
    include_bytes!("../files/photos/11.jpg"),
    include_bytes!("../files/photos/12.jpg"),
];

/// The photo over the newsletter, and the four dishes below it.
const COVER: usize = 0;
const DISHES: [(usize, &str, &str); 4] = [
    (1, "Pancakes, stacked high", "Thin ones, because everybody wants a third. Let the batter rest while the coffee runs."),
    (2, "Cardamom buns", "Roll them the night before. In the morning the oven does the rest, and the smell wakes the house."),
    (3, "Tagliatelle with salmon", "Ten minutes, one pan, and a whole bunch of dill. A little lemon at the end keeps it light."),
    (4, "Tofu from a hot pan", "Press it well, leave it alone until it is brown, and only then add the broccoli."),
];

/// One mail: the account, how many minutes ago, a name for its conversation, its labels, from, subject and text.
type Line = (usize, i64, &'static str, &'static [&'static str], &'static str, &'static str, &'static str);

const HOUR: i64 = 60;
const DAY: i64 = 24 * HOUR;
const NEW: &[&str] = &["INBOX", "UNREAD"];
const READ: &[&str] = &["INBOX"];
const STAR: &[&str] = &["INBOX", "STARRED"];
const CLIENT: &[&str] = &["INBOX", "Label_1"];
const BILL: &[&str] = &["INBOX", "Label_2"];
const SENT: &[&str] = &["SENT"];

/// Mail between people. An empty sender is Ana, and then the third place of the text says to whom it goes.
const LINES: &[Line] = &[
    (0, 12, "call", NEW, "Laura Chen <laura@chenandmoss.example>", "Can we move Thursday's call?",
        "<p>Hi Ana,</p><p>could we move our call on Thursday to 3 pm? The printer only has time for us in the morning.</p><p>And could you bring the paper samples, the uncoated ones too? Then we can choose the cover right there.</p><p>Thanks,<br>Laura</p>"),
    (0, 3 * HOUR, "stand", NEW, "Jonas Weber <jonas@weber-messebau.example>", "Fotos vom Messestand",
        "<p>Hallo Ana,</p><p>kannst du mir bitte bis Freitag die Fotos vom Messestand schicken? Und wie viele Prospekte haben wir noch?</p><p>Viele Gr\u{fc}\u{df}e<br>Jonas</p>"),
    (2, 6 * HOUR, "order", READ, "Bram de Wit <bram@cafedewit.example>", "Forty more menu cards",
        "<p>Hello,</p><p>we are down to our last ten cards. Could you print forty more of the A5 ones, on the same paper as in October? The soup of the day may stay blank, we write it in by hand.</p><p>Best,<br>Bram</p>"),
    (0, DAY + 10 * HOUR, "oil", CLIENT, "Priya Raghunathan <priya@casaoliva.example>", "Label for the olive oil",
        "<p>Hi Ana,</p><p>the olives are pressed, and this year the oil is very green. Could the label be a little darker, so that the bottle does not look empty on the shelf?</p><p>Priya</p>"),
    (0, 9 * HOUR, "oil", SENT, "Priya Raghunathan <priya@casaoliva.example>", "Re: Label for the olive oil",
        "<p>Hi Priya,</p><p>here is the label with the darker green. The harvest year now stands on the neck of the bottle.</p><p>Ana</p>"),
    (0, 8 * HOUR, "oil", CLIENT, "Priya Raghunathan <priya@casaoliva.example>", "Re: Label for the olive oil",
        "<p>This is the one! My father saw it and wanted to know who drew the branch.</p><p>Can we have it in two sizes, for the half litre and for the small gift bottle?</p><p>Priya</p>"),
    (0, DAY + 2 * HOUR, "tea", STAR, "Aiko Tanaka <aiko@hanatea.example>", "Logo for the tea house",
        "<p>Dear Ana,</p><p>we opened the doors this morning, and your sign was the first thing that people took a photo of. Thank you for being so patient with our many questions.</p><p>There will always be a cup of tea for you here.</p><p>Aiko</p>"),
    (1, DAY + 5 * HOUR, "dinner", READ, "Samuel Okoro <samuel.okoro@mail.example>", "Dinner on the 30th?",
        "<p>Ana, are you in town on the 30th? Ines and I are cooking for eight, and there is a chair with your name on it. Bring nothing but a story.</p><p>Sam</p>"),
    (0, DAY + 7 * HOUR, "monday", READ, "Tomas Lindqvist <tomas@chenandmoss.example>", "Notes from Monday",
        "<p>Hi all,</p><p>what we agreed on:</p><ul><li>Ana sends the last page of the catalog on Wednesday.</li><li>Laura books the printer for the week after.</li><li>I ask the shop about the window.</li></ul><p>Tell me if I missed something.</p><p>Tomas</p>"),
    (1, 2 * DAY, "keys", READ, "Lucia Romano <lucia.romano@mail.example>", "The keys are under the blue pot",
        "<p>We leave at six, so just let yourself in. The cat eats twice a day and will tell you that it is three times.</p><p>Lucia</p>"),
    (2, 2 * DAY + 3 * HOUR, "paid", BILL, "Farah Haddad <farah@bakkerijhaddad.example>", "Invoice 0228 is paid",
        "<p>Hello,</p><p>we paid invoice 0228 this morning. The stickers look lovely on the bread bags, and we will need more in spring.</p><p>Farah</p>"),
    (2, DAY + 8 * HOUR, "stickers", READ, "Peter Novak <peter@novakhoney.example>", "Two hundred honey labels",
        "<p>Hello,</p><p>the bees had a good year, so we need two hundred labels instead of the usual hundred and fifty. Same gold edge as before, please.</p><p>Peter</p>"),
    (2, 3 * DAY + 2 * HOUR, "thanks", READ, "Bram de Wit <bram@cafedewit.example>", "They arrived!",
        "<p>The cards are here and they look great on the tables. One guest took one home, which I will count as praise.</p><p>Bram</p>"),
    (0, 3 * DAY, "window", READ, "Ines Duarte <ines@livrariaduarte.example>", "Lettering for the shop window",
        "<p>Hi Ana,</p><p>the window is 2.10 m wide and 1.40 m high, measured this morning. White letters would be best, because the street is dark in the afternoon.</p><p>Ines</p>"),
];

/// Newsletters, each with the days since its issues and their subjects.
const LISTS: &[(&str, &str, &[(i64, &str)])] = &[
    ("The Sunday Table <letter@sundaytable.example>", "easy", &[(7, "A soup that waits for you"), (14, "Bread without kneading"), (21, "Three ways with one pumpkin"), (28, "The case for late breakfast")]),
    ("Garden Letter <news@garden-letter.example>", "easy", &[(4, "What to sow in January"), (18, "Pruning roses without fear"), (32, "The last bulbs of the year")]),
    ("Cinema Club <club@cinemaclub.example>", "closed", &[(2, "This week: two films from Lisbon"), (9, "Members vote for the January film"), (16, "A short night of short films"), (23, "Your seat for Sunday"), (30, "The projector is back")]),
    ("Paper and Ink <hello@paperandink.example>", "easy", &[(3, "Ten papers that feel like cloth"), (12, "Ink that dries in the cold"), (24, "Our winter sale begins")]),
    ("Old Mill Events <news@oldmill.example>", "easy", &[(6, "Concerts by candlelight"), (27, "Tickets for the winter market")]),
    ("Northlane Weekly <weekly@northlane.example>", "easy", &[(5, "How we fold a map"), (13, "Letterpress for beginners"), (19, "A visit to the paper mill"), (33, "Colours of the season")]),
];

/// A page of text as a PDF, for files that somebody might open.
fn page(lines: &[&str]) -> Vec<u8> {
    let text: String = lines.iter().map(|line| format!("({line}) Tj T* ")).collect();
    let text = format!("BT /F 13 Tf 18 TL 72 740 Td {text}ET");
    let parts = [
        "<</Type/Catalog/Pages 2 0 R>>".into(), "<</Type/Pages/Kids[3 0 R]/Count 1>>".into(),
        "<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>".into(),
        format!("<</Length {}>>stream\n{text}\nendstream", text.len()), "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".into(),
    ];
    let (mut out, mut places) = (String::from("%PDF-1.4\n"), vec![]);
    for (n, part) in parts.iter().enumerate() {
        places.push(out.len());
        out += &format!("{} 0 obj{part}endobj\n", n + 1);
    }
    let start = out.len();
    out += "xref\n0 6\n0000000000 65535 f \n";
    out.extend(places.iter().map(|place| format!("{place:010} 00000 n \n")));
    out += &format!("trailer<</Size 6/Root 1 0 R>>\nstartxref\n{start}\n%%EOF\n");
    out.into_bytes()
}

fn file(name: &str, bytes: &[u8]) -> File {
    File { name: name.into(), kind: kind_of(name).into(), id: String::new(), bytes: bytes.to_vec() }
}

/// The newsletter that is open in the first picture.
fn letter() -> String {
    let photo = |n: usize, high: u32, wide: u32| format!("<img width=\"{wide}\" height=\"{high}\" style=\"display:block;border-radius:6px\" src=\"data:image/jpeg;base64,{}\">", STANDARD.encode(PHOTOS[n]));
    let dish = |n: usize, name: &str, text: &str| format!(
        "<td width=\"264\" valign=\"top\" style=\"padding:0 8px 26px\">{}<h3 style=\"margin:14px 0 6px;font:bold 18px Georgia,serif;color:#2b2320\">{name}</h3><p style=\"margin:0;font:14px/21px Helvetica,Arial,sans-serif;color:#5d524c\">{text}</p></td>",
        photo(n, 186, 248));
    format!(
        "<div style=\"display:none\">Lentil soup, a slow roast, one tart and the bread that goes with all of them.</div><table width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" style=\"background:#f6efe6\"><tr><td align=\"center\" style=\"padding:26px 0\"><table width=\"600\" cellpadding=\"0\" cellspacing=\"0\" style=\"background:#fffdfa\">\
         <tr><td align=\"center\" style=\"padding:30px 28px 22px\"><p style=\"margin:0;font:bold 30px Georgia,serif;color:#b5452c\">The Sunday Table</p><p style=\"margin:8px 0 0;font:14px Helvetica,Arial,sans-serif;color:#8a7b72\">A letter about cooking, every week since 2014</p></td></tr>\
         <tr><td style=\"padding:0 28px\">{}</td></tr>\
         <tr><td style=\"padding:24px 28px 26px\"><h1 style=\"margin:0 0 10px;font:bold 27px/33px Georgia,serif;color:#2b2320\">Four things to cook before the year is over</h1><p style=\"margin:0;font:16px/25px Helvetica,Arial,sans-serif;color:#5d524c\">The days between the holidays are long and nobody is in a hurry. Here is what we make when the kitchen is the warmest room in the house.</p></td></tr>\
         <tr><td style=\"padding:0 20px\"><table width=\"560\" cellpadding=\"0\" cellspacing=\"0\"><tr>{}{}</tr><tr>{}{}</tr></table></td></tr>\
         <tr><td align=\"center\" style=\"padding:4px 28px 34px\"><a href=\"https://sundaytable.example/\" style=\"display:inline-block;background:#b5452c;color:#ffffff;font:bold 15px Helvetica,Arial,sans-serif;padding:13px 26px;border-radius:24px;text-decoration:none\">Read all four recipes</a></td></tr>\
         </table></td></tr></table>",
        photo(COVER, 300, 544), dish(DISHES[0].0, DISHES[0].1, DISHES[0].2), dish(DISHES[1].0, DISHES[1].1, DISHES[1].2), dish(DISHES[2].0, DISHES[2].1, DISHES[2].2), dish(DISHES[3].0, DISHES[3].1, DISHES[3].2))
}

/// Everything that the pictures need, as it stands at this moment.
pub fn server(now: i64) -> Server {
    let mut all: Vec<Gmail> = ACCOUNTS.iter().enumerate().map(|(n, address)| {
        let mut gmail = Gmail::honest(Random(n as u64 + 1), now, address);
        gmail.own = [("Label_1", "Clients"), ("Label_2", "Invoices"), ("Label_3", "Family")].map(|(id, name)| (id.into(), name.into())).into();
        gmail
    }).collect();
    // Every mail with its age, so that they can come in the order of their time.
    let mut mails: Vec<(i64, usize, String, Vec<&str>, Letter, String)> = vec![];
    for &(account, ago, talk, labels, who, subject, html) in LINES {
        let mine = labels == SENT;
        let (from, to) = if mine { (ANA[account], who) } else { (who, ANA[account]) };
        mails.push((ago, account, talk.into(), labels.to_vec(), Letter { from: from.into(), to: to.into(), subject: subject.into(), html: html.into(), ..Letter::default() }, String::new()));
    }
    let plain = |from: &str, account: usize, subject: &str, html: &str| Letter { from: from.into(), to: ANA[account].into(), subject: subject.into(), html: html.into(), ..Letter::default() };
    let one_click = |page: &str| format!("List-Unsubscribe: <{PAGES}/{page}>\r\nList-Unsubscribe-Post: List-Unsubscribe=One-Click\r\n");

    mails.push((48, 1, "letter".into(), READ.to_vec(), plain("The Sunday Table <letter@sundaytable.example>", 1, "Four things to cook before the year is over", &letter()), one_click("easy")));
    for (n, &(from, page, issues)) in LISTS.iter().enumerate() {
        for (at, &(days, subject)) in issues.iter().enumerate() {
            let html = format!("<p>Hello,</p><p>this week in our letter: {}. You will find the whole story on our page, with photos and a list of what you need.</p><p>Until next time</p>", subject.to_lowercase());
            let labels = if (n + at) % 3 == 0 && n > 0 { NEW } else { READ };
            mails.push((days * DAY + n as i64 * 47, 1, format!("list{n}-{at}"), labels.to_vec(), plain(from, 1, subject, &html), one_click(page)));
        }
    }

    // Many photos at once, on their cards over the text.
    let photos = PHOTOS.iter().enumerate().map(|(n, photo)| file(&format!("Table {:02}.jpg", n + 1), photo)).collect();
    mails.push((95, 0, "photos".into(), CLIENT.to_vec(), Letter { files: photos, ..plain("Nora Fields <nora@fieldsphoto.example>", 0, "Photos for the winter menu",
        "<p>Hi Ana,</p><p>here are all the photos from Tuesday. Numbers two and five are my favourites for the cover, and the others fit well beside the prices.</p><p>I can still brighten the darker ones, just tell me which.</p><p>Nora</p>") }, String::new()));
    mails.push((130, 1, "code".into(), READ.to_vec(), plain("Harbor Bank <hello@harborbank.example>", 1, "Your code for Harbor Bank",
        "<p>Hello Ana,</p><p>Your verification code is:</p><h1>482 913</h1><p>It is valid for ten minutes. We never ask for it on the phone.</p>"), String::new()));

    // A house where twelve neighbours choose a colour. The answer brings the question along.
    let neighbours = ["Hannah Whitlock", "Tomas Lindqvist", "Nora Fields", "Marta Lind", "Jonas Weber", "Aiko Tanaka", "Samuel Okoro", "Lucia Romano"]
        .map(|name| format!("{name} <{}@mail.example>", name.to_lowercase().replace(' ', "."))).join(", ");
    let question = "Which colour do you like for the front door? The painter needs to know by Friday. I would take the blue.";
    mails.push((DAY, 1, "door".into(), SENT.to_vec(), Letter { from: ANA[1].into(), to: "Olaf Berg <olaf.berg@mail.example>".into(), cc: neighbours.clone(), subject: "Paint for the front door".into(), html: format!("<p>Hello neighbours,</p><p>{question}</p><p>Ana</p>"), ..Letter::default() }, String::new()));
    mails.push((4 * HOUR, 1, "door".into(), READ.to_vec(), Letter { from: "Olaf Berg <olaf.berg@mail.example>".into(), to: ANA[1].into(), cc: neighbours, subject: "Re: Paint for the front door".into(), html: format!(
        "<div>The blue it is, seven votes to two. The painter comes on Thursday at nine, so please use the back door that morning.</div><div><br></div><div>Olaf</div><br><div class=\"gmail_quote\"><div class=\"gmail_attr\">On Thursday Ana Reyes wrote:<br></div>\
         <blockquote class=\"gmail_quote\" style=\"margin:0 0 0 1ex;border-left:1px solid #ccc;padding-left:1ex\"><div>{question}</div></blockquote></div>"), ..Letter::default() }, String::new()));

    // A meeting in three days.
    let start = engine::when::midnight((now / 1000) as u32, -3) + 14 * 3600;
    let calendar = format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:review@chenandmoss.example\r\nSEQUENCE:0\r\nDTSTART:{}\r\nDTEND:{}\r\nSUMMARY:Spring catalog review\r\nLOCATION:Studio 2\\, second floor\r\n\
         ORGANIZER;CN=Hannah Whitlock:mailto:hannah@chenandmoss.example\r\nATTENDEE;CN=Ana Reyes;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{}\r\nATTENDEE;CN=Tomas Lindqvist;PARTSTAT=ACCEPTED:mailto:tomas@chenandmoss.example\r\n\
         ATTENDEE;CN=Laura Chen;PARTSTAT=ACCEPTED:mailto:laura@chenandmoss.example\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n", in_greenwich(start), in_greenwich(start + 3600), ACCOUNTS[0]);
    mails.push((5 * HOUR, 0, "review".into(), NEW.to_vec(), Letter { calendar: Some(calendar), ..plain("Hannah Whitlock <hannah@chenandmoss.example>", 0, "Invitation: Spring catalog review",
        "<p>Hi Ana,</p><p>we go through the new catalog page by page, with coffee. Please bring the label samples.</p><p>Hannah</p>") }, String::new()));

    // Papers whose words the search finds.
    let papers = vec![file("Berth contract.pdf", include_bytes!("../files/contract.pdf")), file("Receipt 118.pdf", include_bytes!("../files/receipt.pdf"))];
    mails.push((10 * HOUR, 1, "marina".into(), READ.to_vec(), Letter { files: papers, ..plain("Marta Lind <marta.lind@mail.example>", 1, "Papers for the marina",
        "<p>Hello Ana,</p><p>here is the contract for the berth, and the receipt from last summer. Sign the last page when you have a minute.</p><p>Marta</p>") }, String::new()));
    let invoice = page(&["Northlane Print", "", "Invoice 0231", "400 menu cards, A5, uncoated paper", "Total: 312.00", "Payment is due on 12 January."]);
    mails.push((DAY + HOUR, 0, "invoice".into(), BILL.to_vec(), Letter { files: vec![file("Invoice 0231.pdf", &invoice)], ..plain("Northlane Print <jobs@northlane.example>", 0, "Invoice 0231 for the menu cards",
        "<p>Hello Ana,</p><p>the 400 cards are on their way to you. Invoice 0231 is attached, and payment is due on 12 January.</p><p>Thank you for printing with us.</p><p>Northlane Print</p>") }, String::new()));
    let proof = page(&["Spring catalog", "", "Proof 3, pages 1 to 24"]);
    mails.push((2 * DAY + HOUR, 0, "proof".into(), READ.to_vec(), Letter { files: vec![file("Proof 3.pdf", &proof)], ..plain("Northlane Print <jobs@northlane.example>", 0, "Proof 3 of the spring catalog",
        "<p>Hello Ana,</p><p>the third proof is ready. We moved the page numbers as you asked. If all is well, we print next week, and the invoice follows then.</p><p>Northlane Print</p>") }, String::new()));
    mails.push((DAY + 9 * HOUR, 1, "parcel".into(), READ.to_vec(), plain("Fern and Pine <hello@fernandpine.example>", 1, "Your order is on its way",
        "<p>Hello Ana,</p><p>your parcel with two linen aprons left us today and should be with you on Tuesday.</p><p>Fern and Pine</p>"), String::new()));

    // Two senders who are not who they say they are.
    let honest = "Authentication-Results: mx.google.com; dmarc=pass (p=NONE sp=NONE dis=NONE) header.from=mail.example\r\n";
    mails.push((DAY + 3 * HOUR, 1, "limited".into(), READ.to_vec(), plain("PayPal Support <help@paypa1.example>", 1, "Your account is limited",
        "<p>Dear customer,</p><p>we noticed a sign-in that we do not know. Please confirm your account within 24 hours, or it will be closed.</p><p><a href=\"https://login.elsewhere.example/\">Confirm my account</a></p>"), honest.into()));
    mails.push((DAY + 6 * HOUR, 2, "bank".into(), READ.to_vec(), plain("Northlane Print <jobs@northlane.example>", 2, "New bank details for invoice 0231",
        "<p>Hello,</p><p>our bank has changed. From today on, please pay invoice 0231 to the account below, and send us the receipt.</p><p>Northlane Print</p>"),
        "Authentication-Results: mx.google.com; dmarc=fail (p=NONE sp=NONE dis=NONE) header.from=northlane.example\r\n".into()));

    mails.sort_by_key(|mail| -mail.0);
    let mut talks = HashMap::new();
    for (n, (ago, account, talk, labels, letter, heads)) in mails.into_iter().enumerate() {
        let gmail = &mut all[account];
        gmail.now = now - ago * 60_000;
        let raw = String::from_utf8(letter.raw(&format!("album{n}.{}", ACCOUNTS[account]), (gmail.now / 1000) as u32)).expect("the engine writes text");
        let id = gmail.arrive(&labels, &format!("{heads}{raw}"), talks.get(&talk).copied());
        talks.entry(talk).or_insert(id);
    }
    Server::of(all.into_iter().map(|mut gmail| { gmail.now = now; Account { gmail, token: 0, revoked: false, closed: false } }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pictures look for their mails by these words, and the ones at the top are opened without a search.
    #[test]
    fn has_what_the_pictures_look_for() {
        let server = server(1_800_000_000_000);
        let all: Vec<String> = server.accounts.iter().flat_map(|account| account.gmail.told()["mails"].as_array().unwrap().clone()).map(|mail| mail["subject"].as_str().unwrap().to_string()).collect();
        let words = ["Thursday's call", "Four things", "winter menu", "Harbor Bank", "Messestand", "front door", "Invitation", "Forty more", "olive oil", "limited", "bank details", "sow in January", "marina", "Notes from Monday"];
        for words in words {
            assert!(all.iter().any(|subject| subject.contains(words)), "{words}");
        }
        assert_eq!(server.accounts.len(), ACCOUNTS.len());
        assert!(page(&["One"]).ends_with(b"%%EOF\n"));
    }
}
