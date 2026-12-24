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
        event: Default::default(),
        unproven: false, unchecked: false,
        sizes: vec![],
        reply: String::new(),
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
        store.add_account(&Account { id: id as u16, name: name.into(), address: engine::people::addresses(&address(id)).remove(0).1, color, service: String::new() })?;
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

/// Landscapes in 24 colours: a sky, a sun and two hills. Made once, because a mailbox has thousands of them.
fn pictures() -> &'static [String] {
    static ALL: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| (0..24).map(|n| base64::Engine::encode(&base64::engine::general_purpose::STANDARD, landscape(n as f32))).collect())
}

/// A PNG of 560 by 300, which is a box of the newsletter on a sharp screen.
fn landscape(n: f32) -> Vec<u8> {
    const WIDE: usize = 560;
    const HIGH: usize = 300;
    let color = |turn: f32, light: f32| [0.0, 1.0, 2.0].map(|part| light + (1.0 - light) * 0.55 * (n * 0.262 + turn + part * 2.094).cos());
    let (sky, far, near) = (color(0.0, 0.72), color(0.7, 0.52), color(1.0, 0.36));
    let (across, up) = (120.0 + n * 97.0 % 320.0, 90.0 + n * 31.0 % 50.0);
    let mut above = vec![0; WIDE * 3];
    let mut rows = Vec::with_capacity(HIGH * (WIDE * 3 + 1));
    for y in 0..HIGH {
        let row: Vec<u8> = (0..WIDE).flat_map(|x| {
            let (x, y) = ((x & !1) as f32, y as f32);
            // Few steps at the edges keep the file small.
            let hill = |height: f32, swing: f32, long: f32| ((y - height - swing * (x / long + n).sin() + 0.5).clamp(0.0, 1.0) * 3.0).round() / 3.0;
            let layers = [([1.0; 3], ((62.5 - (x - across).hypot(y - up)).clamp(0.0, 1.0) * 3.0).round() / 3.5), (far, hill(190.0, 34.0, 95.0)), (near, hill(238.0, 26.0, 70.0))];
            layers.into_iter().fold(sky, |under, (over, much)| [0, 1, 2].map(|part| under[part] + (over[part] - under[part]) * much)).map(|part| (part.clamp(0.0, 1.0) * 255.0) as u8)
        }).collect();
        // Each byte as the difference from the one above it, which is almost always none.
        rows.push(2);
        rows.extend(row.iter().zip(&above).map(|(now, above)| now.wrapping_sub(*above)));
        above = row;
    }
    png(WIDE, HIGH, &rows)
}

fn png(wide: usize, high: usize, rows: &[u8]) -> Vec<u8> {
    let mut packed = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
    std::io::Write::write_all(&mut packed, rows).expect("memory takes everything");
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let head = [&(wide as u32).to_be_bytes()[..], &(high as u32).to_be_bytes(), &[8, 2, 0, 0, 0]].concat();
    for (kind, bytes) in [(b"IHDR", head), (b"IDAT", packed.finish().expect("memory takes everything")), (b"IEND", vec![])] {
        let mut sum = flate2::Crc::new();
        sum.update(kind);
        sum.update(&bytes);
        png.extend([&(bytes.len() as u32).to_be_bytes()[..], kind, &bytes, &sum.sum().to_be_bytes()].concat());
    }
    png
}

/// The logo of an invented shop: a sail over water, beside bars that stand for its name.
pub fn logo() -> String {
    const WIDE: usize = 240;
    const HIGH: usize = 80;
    let mut rows = Vec::with_capacity(HIGH * (WIDE * 3 + 1));
    for y in 0..HIGH {
        rows.push(0);
        for x in 0..WIDE {
            let sail = x >= 14 && x < 14 + y * 2 / 3 && (12..52).contains(&y);
            let water = (10..70).contains(&x) && (56..66).contains(&y);
            let name = [(88, 14, 22), (108, 14, 30), (130, 40, 30), (152, 14, 60), (176, 30, 40), (200, 14, 20)].iter().any(|(from, top, high)| (*from..from + 12).contains(&x) && (*top..top + high).contains(&y));
            rows.extend(if sail || name { [18, 52, 86] } else if water { [0, 122, 255] } else { [255; 3] });
        }
    }
    base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png(WIDE, HIGH, &rows))
}

/// Tables and pictures.
fn newsletter(n: usize, subject: &str) -> String {
    let mut cells = String::new();
    for k in 0..12 {
        let picture = &pictures()[mix(n, 20 + k) % 24];
        cells += &format!(
            "<td width=\"290\" valign=\"top\" style=\"padding:10px\"><img width=\"270\" height=\"145\" style=\"display:block;border-radius:6px\" \
             src=\"data:image/png;base64,{picture}\"><h3 style=\"font:600 16px Helvetica;margin:12px 0 4px\">{}</h3><p style=\"font:13px/1.5 Helvetica;\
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

#[cfg(test)]
mod tests {
    /// The app shows no SVG, so the invented pictures have to be of a kind that it does show.
    #[test]
    fn pictures_can_be_read() {
        for picture in super::pictures() {
            let bytes = engine::page::inside(&format!("data:image/png;base64,{picture}")).expect("base64");
            assert!(bytes.starts_with(b"\x89PNG") && bytes.len() < 9000, "{} bytes", bytes.len());
        }
        if let Ok(folder) = std::env::var("PICTURES") {
            (0..24).for_each(|n| std::fs::write(format!("{folder}/{n}.png"), super::landscape(n as f32)).unwrap());
        }
    }
}
