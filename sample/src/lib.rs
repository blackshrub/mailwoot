//! Invented mail to try and measure the app with. No real person, company or address is in here.
pub mod corpus;

use std::error::Error;
use std::path::Path;

use engine::index::{DRAFT, FILES, FLAGGED, INBOX, Mail, SENT, SPAM, TRASH, UNREAD};
use engine::store::{Account, Head, New, Store};
use engine::words::Words;

const ACCOUNTS: [(&str, u32); 21] = [
    ("Studio", 0xa1887f), ("billing@northlane.example", 0x6d4c41), ("Meetings", 0xffcc80),
    ("orders@harborgoods.example", 0xfb8c00), ("Warehouse", 0xfff59d), ("shipping@harborgoods.example", 0xfdd835),
    ("Street Fair", 0xc5e1a5), ("hello@fernandpine.example", 0x43a047), ("Household", 0x80deea),
    ("archive@fernandpine.example", 0x00acc1), ("Design Team", 0xb3e5fc), ("Personal", 0x1e88e5),
    ("Cooking Class", 0x9fa8da), ("events@oldmill.example", 0x3949ab), ("Bookshop", 0xce93d8),
    ("service@oldmill.example", 0x8e24aa), ("Cycling Club", 0xf48fb1), ("Taxes", 0xec407a),
    ("jobs@northlane.example", 0xef9a9a), ("Subscriptions", 0xe53935), ("Backup", 0xb0bec5),
];

const PEOPLE: [&str; 16] = [
    "Hannah Whitlock", "Marcus Oyelaran", "Harbor Goods", "Priya Raghunathan", "Fern and Pine", "Tomas Lindqvist",
    "Elena Marchetti", "The Sunday Table", "Daniel Okafor", "Old Mill Events", "Mira Anggraini", "Northlane Print",
    "Samuel Berg", "Customer Care", "Ines Carvalho", "Paper and Ink",
];
const SUBJECTS: [&str; 14] = [
    "Quote for 100 ml glass bottles", "Re: Thursday's meeting", "Invoice for December", "Photos from Saturday",
    "Your order has been shipped", "Second payment received", "Label design, version three",
    "Dinner at the end of the year with the whole family", "Weekly newsletter: ten recipes for the rainy season",
    "Samples of the pump caps", "Re: Re: Box sizes for overseas orders", "Warehouse stock report", "Meeting notes and next steps",
    "Your subscription renews soon",
];
const PREVIEWS: [&str; 8] = [
    "Good afternoon, and thank you for the order. Attached are the prices for one, three and five thousand pieces. Delivery to the warehouse is included, and the offer stands until the end of the month. Reply to this mail if anything should change.",
    "I moved the meeting to two in the afternoon, because the room is taken until lunch. Please bring the colour samples from last time and the questions from the warehouse, so that we can decide on the spot.",
    "Thank you for shopping with us. Your parcel left our warehouse this morning and should arrive within three working days. You can follow it with the number below or write to us when something is missing.",
    "Attached is invoice 0231 for this month's work. Payment is due on the twenty-eighth. Please send the receipt of the transfer to this address when it is done.",
    "Hi, here are the photos. Numbers four and seven are the best ones to print. The rest are in the shared folder, so take whichever you like.",
    "Version three has larger type and a darker green. Please check the spelling on the back once more before it goes to print tomorrow morning.",
    "This week: a simple soup, three ways to keep herbs fresh, and a cake that needs no oven. Read on for the full list and the answers to last week's questions from our readers.",
    "Only two boxes of white caps are left. If next week's order goes ahead, we have to buy more before Wednesday, or it will ship late.",
];
const NAMES: [&str; 7] =
    [
    "Quote-0231.pdf", "Meeting notes.docx", "Stock December.xlsx", "IMG_0412.jpg", "Invoice.pdf", "label-design-v3.ai", "Delivery note.docx",
];
/// A fixed, well spread number for a conversation, so that the same mail always looks the same.
fn mix(n: usize, salt: u64) -> usize {
    let mut x = (n as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ salt.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    (x ^ x >> 32) as usize
}

/// Mail `n`, counted from the newest. `now` is when the newest one came.
pub fn mail(words: &corpus::Words, n: usize, now: u32) -> New {
    let person = mix(n, 1) % PEOPLE.len();
    // Every third mail belongs to the conversation of a newer one.
    let thread = if mix(n, 8).is_multiple_of(3) { n - mix(n, 9) % 900.min(n + 1) } else { n };
    let account = mix(thread, 10) % ACCOUNTS.len();
    let own = address(account);
    let other = format!("{} <{}@{}.example>", PEOPLE[person], PEOPLE[person].to_lowercase().replace(' ', "."), ["mail", "post", "office"][mix(person, 3) % 3]);
    let first = mix(n, 5) % (NAMES.len() - 1);
    let files = if mix(n, 7) % 10 < 3 { NAMES[first..first + 1 + mix(n, 6) % 2].join("\n") } else { String::new() };
    let mut flags = match mix(n, 12) % 1000 {
        0..150 => SENT,
        150..153 => DRAFT,
        153..165 => SPAM | UNREAD,
        165..190 => TRASH,
        _ => INBOX,
    };
    for (flag, on) in [(FILES, !files.is_empty()), (FLAGGED, mix(n, 13).is_multiple_of(90)), (UNREAD, flags & INBOX != 0 && (n < 60 && mix(n, 4).is_multiple_of(5) || mix(n, 4).is_multiple_of(9000)))] {
        flags |= if on { flag } else { 0 };
    }
    let mine = flags & (SENT | DRAFT) != 0;
    let subject = SUBJECTS[mix(thread, 2) % SUBJECTS.len()];
    New {
        gmail: n as u64,
        history: 0,
        mail: Mail { id: 0, account: account as u16, thread: thread as u64, date: now - (n * 540 + mix(n, 14) % 500) as u32, flags, labels: vec![] },
        head: Head {
            from: if mine { own.clone() } else { other.clone() },
            to: if mine { other } else { own },
            subject: subject.into(),
            preview: PREVIEWS[mix(n, 3) % PREVIEWS.len()].into(),
            files,
        },
        leave: if mine || !person.is_multiple_of(3) { String::new() } else { "1<https://list.example/leave>".into() },
        // The mails at the top are read by people, the others are there to be searched.
        body: Some(format!("{}<p>{}</p>", body(n, PEOPLE[person], subject), if n < 60 { String::new() } else { corpus::mail(words, n).body })),
    }
}

fn address(account: usize) -> String {
    let name = ACCOUNTS[account].0;
    if name.contains('@') { name.into() } else { format!("{name} <{}@mail.example>", name.to_lowercase().replace(' ', ".")) }
}

/// Fills an empty folder with accounts and `count` mails, all of them ready for search.
pub fn fill(dir: &Path, count: usize, now: u32) -> Result<(), Box<dyn Error>> {
    std::fs::create_dir_all(dir)?;
    let mut store = Store::open(&dir.join("mail.db"))?;
    let index = Words::open(&dir.join("words"))?;
    for (id, (name, color)) in ACCOUNTS.into_iter().enumerate() {
        store.add_account(&Account { id: id as u16, name: name.into(), address: engine::people::addresses(&address(id)).remove(0).1, color })?;
    }
    let words = corpus::Words::new(300_000);
    let mut after = 0;
    for from in (0..count).step_by(2000) {
        let mut mails: Vec<New> = (from..(from + 2000).min(count)).map(|n| mail(&words, n, now)).collect();
        store.add(&mut mails)?;
        while store.feed(&index, &mut after, 2000)? > 0 {}
        if index.is_full() || from + 2000 >= count {
            store.fed(&index.flush()?)?;
        }
    }
    Ok(())
}

/// The text of a mail: plain, simple HTML, or a newsletter made of tables and pictures.
fn body(n: usize, from: &str, subject: &str) -> String {
    let text = PREVIEWS[mix(n, 3) % PREVIEWS.len()];
    // Large newsletters are rarer in old mail, or making them would take longer than everything else.
    match mix(n, 11) % if n < 3000 { 3 } else { 30 } {
        0 => newsletter(n, subject),
        k if k % 2 == 0 => format!("<div>{}</div>", format!("{text}<br><br>").repeat(3)),
        _ => format!(
            "<div style=\"font-family:Helvetica;font-size:14px;line-height:1.5\"><p>Hello,</p><p>{text}</p><ul><li>{}</li><li>{}</li></ul>\
             <p>{text}</p><p>Best regards,<br><b>{}</b></p><blockquote style=\"border-left:2px solid #ccc;margin:0;padding-left:12px;color:#666\">{}</blockquote></div>",
            SUBJECTS[mix(n, 12) % SUBJECTS.len()], SUBJECTS[mix(n, 13) % SUBJECTS.len()], from, format!("<p>{text}</p>").repeat(4)
        ),
    }
}

/// Tables and pictures.
fn newsletter(n: usize, subject: &str) -> String {
    let mut cells = String::new();
    for k in 0..12 {
        let hue = mix(n, 20 + k) % 360;
        let picture = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' width='560' height='300'><defs><linearGradient id='g'><stop stop-color='hsl({hue},70%,60%)'/>\
             <stop offset='1' stop-color='hsl({},70%,45%)'/></linearGradient></defs><rect width='560' height='300' fill='url(#g)'/>\
             <circle cx='{}' cy='150' r='90' fill='white' fill-opacity='.35'/></svg>",
            (hue + 60) % 360, 100 + mix(n, 40 + k) % 360
        ).replace('%', "%25").replace('#', "%23").replace('<', "%3C").replace('>', "%3E");
        cells += &format!(
            "<td width=\"290\" valign=\"top\" style=\"padding:10px\"><img width=\"270\" height=\"145\" style=\"display:block;border-radius:6px\" \
             src=\"data:image/svg+xml,{picture}\"><h3 style=\"font:600 16px Helvetica;margin:12px 0 4px\">{}</h3><p style=\"font:13px/1.5 Helvetica;\
             color:#555;margin:0\">{}</p><a href=\"https://example.com/{k}\" style=\"display:inline-block;margin-top:10px;background:#d9480f;color:#fff;\
             padding:8px 16px;border-radius:4px;font:600 13px Helvetica;text-decoration:none\">Read</a></td>{}",
            SUBJECTS[mix(n, 60 + k) % SUBJECTS.len()], &PREVIEWS[mix(n, 80 + k) % PREVIEWS.len()][..110],
            if k % 2 == 1 { "</tr><tr>" } else { "" }
        );
    }
    format!(
        "<table width=\"100%\" bgcolor=\"#f3f0ea\" cellpadding=\"0\" cellspacing=\"0\"><tr><td align=\"center\"><table width=\"606\" bgcolor=\"#ffffff\" \
         cellpadding=\"0\" cellspacing=\"0\"><tr><td colspan=\"2\" style=\"background:#22313f;color:#fff;padding:28px;font:700 26px Georgia\">{}</td></tr>\
         <tr>{cells}</tr></table></td></tr></table>", subject
    )
}
