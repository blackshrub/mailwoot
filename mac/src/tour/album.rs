//! The pictures for the README and mailwoot.com, taken by `--tour <folder> --album yes` with the mail of `trial/src/album.rs`. Every step has a name that
//! says what its picture shows. The drafts are written by the model of macOS, never by a script.
use super::*;
use crate::settings::{Own, Rule, Settings, Text};

/// Who is on the pictures: address, ground, skin, hair, shirt, and which hair. Drawn here, because the photo of a real person would say things that they did not.
const PEOPLE: [(&str, &str, &str, &str, &str, u8); 15] = [
    ("laura@chenandmoss.example", "#ffd9c7", "#f3c9a5", "#2a211f", "#d9534f", 1), ("jonas@weber-messebau.example", "#cfe3ff", "#f6d3b8", "#b9803f", "#2f5d8a", 0),
    ("bram@cafedewit.example", "#fff0c2", "#f4cdb0", "#8a4b2a", "#3d7a5a", 4), ("priya@casaoliva.example", "#dff2d8", "#c98f63", "#1f1716", "#e0a32e", 2),
    ("aiko@hanatea.example", "#ffe1ea", "#f5d2b3", "#1d1a1c", "#7b5ea7", 3), ("samuel.okoro@mail.example", "#d7ecf5", "#8a5a3c", "#191413", "#f2b632", 5),
    ("tomas@chenandmoss.example", "#e6e2ff", "#f7d8c2", "#d8b26a", "#40506b", 0), ("lucia.romano@mail.example", "#ffe6cc", "#eab98f", "#5a2e1c", "#2d8f8a", 2),
    ("farah@bakkerijhaddad.example", "#e3f0ea", "#dba57c", "#2b1d18", "#c2577b", 1), ("ines@livrariaduarte.example", "#fbe3f4", "#e9b892", "#3a2520", "#4b7bd1", 3),
    ("nora@fieldsphoto.example", "#d9f0ee", "#f8d7c4", "#c4562f", "#33475b", 1), ("hannah@chenandmoss.example", "#fdeccb", "#f7d5bd", "#e2b65c", "#7a3f5c", 3),
    ("olaf.berg@mail.example", "#dbe6f0", "#f5cfb6", "#9aa1a8", "#56734f", 4), ("marta.lind@mail.example", "#efe4ff", "#f6d2ba", "#a45a35", "#d9772b", 2),
    ("ana.reyes@mail.example", "#ffe3d6", "#e8b48c", "#33211c", "#1f7a8c", 2),
];

/// The marks of the shops and letters, by their domain.
const SHOPS: [(&str, &str); 9] = [
    ("sundaytable.example", r##"<rect width="64" height="64" fill="#b5452c"/><path d="M14 34h36a18 18 0 0 1-36 0z" fill="#fff"/><path d="M26 26c-4-5 4-7 0-12M38 26c-4-5 4-7 0-12" fill="none" stroke="#fff" stroke-width="3" stroke-linecap="round"/>"##),
    ("garden-letter.example", r##"<rect width="64" height="64" fill="#e6f2df"/><path d="M32 54V30" stroke="#3c7a3f" stroke-width="4" stroke-linecap="round"/><path d="M32 34C16 34 13 22 14 14c12 0 18 8 18 20zM32 28c0-10 6-17 18-17 0 11-6 17-18 17z" fill="#4f9b52"/>"##),
    ("cinemaclub.example", r##"<rect width="64" height="64" fill="#1f1b2e"/><circle cx="32" cy="32" r="20" fill="#f4c542"/><circle cx="32" cy="32" r="4" fill="#1f1b2e"/><g fill="#1f1b2e"><circle cx="32" cy="20" r="5"/><circle cx="32" cy="44" r="5"/><circle cx="20" cy="32" r="5"/><circle cx="44" cy="32" r="5"/></g>"##),
    ("paperandink.example", r##"<rect width="64" height="64" fill="#eef1fb"/><path d="M32 10c12 16 16 22 16 30a16 16 0 0 1-32 0c0-8 4-14 16-30z" fill="#1d2a6d"/>"##),
    ("oldmill.example", r##"<rect width="64" height="64" fill="#f3b23c"/><path d="M32 32L12 20l6-6zM32 32l12-20 6 6zM32 32l20 12-6 6zM32 32L20 52l-6-6z" fill="#5a2d0c"/>"##),
    ("northlane.example", r##"<rect width="64" height="64" fill="#e5484d"/><path d="M20 46V18l24 28V18" fill="none" stroke="#fff" stroke-width="7" stroke-linejoin="round" stroke-linecap="round"/>"##),
    ("fernandpine.example", r##"<rect width="64" height="64" fill="#f1f6ee"/><path d="M32 8l13 19h-7l11 16H36v11h-8V43H15l11-16h-7z" fill="#2f7d4f"/>"##),
    ("harborbank.example", r##"<rect width="64" height="64" fill="#0b4f6c"/><path d="M32 14v34M22 24h20M14 36c2 12 10 16 18 16s16-4 18-16" fill="none" stroke="#fff" stroke-width="5" stroke-linecap="round"/>"##),
    ("studionorte.example", r##"<rect width="64" height="64" fill="#14213d"/><path d="M32 10l6 22-6 22-6-22z" fill="#fca311"/><path d="M10 32l22-6 22 6-22 6z" fill="#fff"/>"##),
];

fn face(ground: &str, skin: &str, hair: &str, shirt: &str, style: u8) -> String {
    let (behind, before) = match style {
        // Short.
        0 => (String::new(), format!(r#"<path d="M20 29c-1-13 5-18 13-18s13 5 11 18c-2-6-5-8-8-9-5 2-11 1-13 3-2 1-2 3-3 6z" fill="{hair}"/>"#)),
        // Long and straight.
        1 => (format!(r#"<path d="M17 50V28c0-11 6-17 15-17s15 6 15 17v22z" fill="{hair}"/>"#), format!(r#"<path d="M20 29c0-9 5-14 12-14s12 5 12 14c-5-1-9-4-11-8-3 4-8 7-13 8z" fill="{hair}"/>"#)),
        // Long and full.
        2 => (format!(r#"<path d="M14 48c-3-8 1-11 1-19 0-11 7-18 17-18s17 7 17 18c0 8 4 11 1 19-6 4-30 4-36 0z" fill="{hair}"/>"#), format!(r#"<path d="M20 30c0-9 4-15 12-15s12 6 12 15c-2-5-5-9-9-10-5 1-12 4-15 10z" fill="{hair}"/>"#)),
        // A bun.
        3 => (format!(r#"<circle cx="32" cy="9" r="6" fill="{hair}"/><path d="M19 33c-2-14 4-21 13-21s15 7 13 21z" fill="{hair}"/>"#), format!(r#"<path d="M20 29c1-9 5-14 12-14s11 5 12 14c-3-6-7-8-12-8s-9 2-12 8z" fill="{hair}"/>"#)),
        // Short, with a beard.
        4 => (String::new(), format!(r#"<path d="M20 28c-1-12 5-17 12-17s13 5 12 17c-2-5-4-7-6-8H26c-3 1-5 4-6 8zM20 31c1 13 6 17 12 17s11-4 12-17c-2 5-5 6-7 6H27c-2 0-5-1-7-6z" fill="{hair}"/>"#)),
        // Very short.
        _ => (String::new(), format!(r#"<path d="M20 27c0-11 5-15 12-15s12 4 12 15c-2-4-4-6-7-6H27c-3 0-5 2-7 6z" fill="{hair}"/>"#)),
    };
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" fill="{ground}"/>{behind}<path d="M8 66c1-13 11-18 24-18s23 5 24 18z" fill="{shirt}"/><path d="M27 40h10v8c0 6-10 6-10 0z" fill="{skin}"/>
        <ellipse cx="32" cy="30" rx="12" ry="14.500" fill="{skin}"/>{before}<circle cx="27.500" cy="31" r="1.500" fill="#2b2220"/><circle cx="36.500" cy="31" r="1.500" fill="#2b2220"/><path d="M28 37.500c2 2.500 6 2.500 8 0" fill="none" stroke="#2b2220" stroke-width="1.600" stroke-linecap="round"/></svg>"##)
}

fn style(name: &str) {
    prefs::choose(|settings| settings.look = name.into());
}

/// One way that the window can be: its style, its colours, where the open mail stands, the size of everything, and whether the window is as small as it gets.
fn as_one(look: &str, colours: &str, stands: &str, zoom: u8, small: bool) {
    let (wide, high) = if small { (900.0, 500.0) } else { (1440.0, 860.0) };
    with_window(|w| w.window.setContentSize(NSSize::new(wide, high)));
    prefs::choose(|settings| (settings.look, settings.reading_pane, settings.zoom) = (look.into(), stands.into(), zoom));
    theme(colours);
    open("winter menu");
}

/// The settings of somebody who has used Mailwoot for a while.
fn dress() {
    for (address, ground, skin, hair, shirt, style) in PEOPLE {
        crate::faces::invent(address, face(ground, skin, hair, shirt, style).as_bytes());
    }
    for (place, shape) in SHOPS {
        let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">{shape}</svg>"#);
        for who in ["", "letter@", "news@", "club@", "hello@", "weekly@", "jobs@", "ana@", "orders@"] {
            crate::faces::invent(&format!("{who}{place}"), svg.as_bytes());
        }
    }
    prefs::choose(|settings: &mut Settings| {
        for (address, name, sender) in [("ana@studionorte.example", "Studio", "Ana Reyes"), ("ana.reyes@mail.example", "Personal", "Ana Reyes"), ("orders@studionorte.example", "Orders", "Studio Norte")] {
            settings.accounts.insert(address.into(), Own { name: name.into(), sender: sender.into(), ..Own::default() });
        }
        let text = |title: &str, subject: &str, html: &str, raw: bool| Text { title: title.into(), subject: subject.into(), html: html.into(), raw };
        settings.signatures = vec![text("Studio Norte", "", "<table><tr><td style=\"border-left:3px solid #fca311;padding-left:12px\"><b>Ana Reyes</b><br>Studio Norte, menus and labels<br><a href=\"https://studionorte.example\">studionorte.example</a></td></tr></table>", true)];
        settings.templates = vec![
            text("Quote for menu cards", "Your menu cards", "<p>Hello,</p><p>thank you for asking. A hundred A5 cards on uncoated paper take five working days. Please send me the text, and you get a first proof within two days.</p><p>Ana</p>", false),
            text("Proof is ready", "Your proof is ready", "<p>Hello,</p><p>your proof is attached. Please read every price once more before you say yes.</p><p>Ana</p>", false),
            text("Thank you", "Thank you", "<p>Thank you for working with us this year.</p>", false),
        ];
    });
    crate::faced(&|_| true);
    with_window(|w| w.window.setContentSize(NSSize::new(1320.0, 820.0)));
}

/// What Ana types before the model writes.
const NOTES: &str = "3 pm ok. will bring the samples. need the final size from you";

/// Opens the mail whose subject has these words, wherever it stands in the list. A row near the top is opened with the list at its beginning.
fn open(words: &str) {
    crate::toast::hide();
    with_window(|w| {
        for from in 0..w.list.len() {
            w.list.show_from(from);
            w.list.lay_out();
            if let Some(row) = w.list.holding(words) {
                w.list.show_from(if row < 4 { 0 } else { row - 2 });
                w.list.reveal(row);
                w.list.lay_out();
                return click(row, Held::empty());
            }
        }
    });
}

/// The numbers that we draw on the icon in the Dock ourselves, each in a file.
fn numbers() {
    let Some(folder) = crate::option("--tour") else { return };
    for text in ["4", "27", "99+"] {
        if let Some(tiff) = crate::tile::picture(text).and_then(|picture| picture.TIFFRepresentation()) {
            _ = std::fs::write(format!("{folder}/icon-{text}.tiff"), tiff.to_vec());
        }
    }
}

/// Pictures one after the other while something moves, as fast as macOS gives them.
fn burst(name: &'static str) {
    let Some(folder) = crate::option("--tour") else { return };
    std::thread::spawn(move || {
        for n in 0..16 {
            let path = format!("{folder}/zz-{name}-{n:02}.png");
            there(move || {
                if n < 4 {
                    reader::with_front(|reader| println!("{name} {n}: {}", reader.paper.runs()));
                }
                with_window(|w| measure::shoot(&w.window, &path));
            });
            std::thread::sleep(Duration::from_millis(12));
        }
    });
}

/// The sound of a mail that has left is to be heard.
fn sounds() -> bool {
    objc2_app_kit::NSSound::soundNamed(objc2_foundation::ns_string!("Blow")).is_some_and(|sound| sound.isPlaying())
}

fn is_open(words: &str) -> bool {
    let mut open = false;
    reader::with_front(|reader| open = reader.paper.title().contains(words));
    open
}

fn answer(notes: &str) {
    if let Some(mail) = mails().first() {
        composer::open(Start::Answer(*mail, false));
    }
    typed(notes);
}

/// A finished draft that speaks to this person.
/// The window in front as wide as a phone shows it well, or as wide as it was.
fn small(on: bool) {
    let size = if on { NSSize::new(480.0, 460.0) } else { NSSize::new(1100.0, 672.0) };
    front().inspect(|window| window.setContentSize(size));
}

fn drafted(name: &str) -> bool {
    let (text, writes) = composer::in_front();
    !writes && text.contains(name)
}

fn all_mail() {
    with_window(|w| { w.header.search(""); w.places.choose(START); });
}

fn page(tab: Tab) {
    prefs::open(tab, None);
}

/// All of them, or with `--album draft,the-file` the first one and those whose names begin so.
pub fn steps() -> Vec<Step> {
    let only = crate::option("--album").filter(|only| only != "yes");
    all().into_iter().enumerate().filter(|(n, step)| *n == 0 || only.as_ref().is_none_or(|only| only.split(',').any(|name| step.0.replace(' ', "-").starts_with(name)))).map(|(_, step)| step).collect()
}

fn all() -> Vec<Step> {
    vec![
        ("dress", dress, Late(|| { let mut all = false; with_window(|w| all = w.list.len() > 20 && w.list.subjects()[0].contains("Thursday")); all }), Nothing),
        ("window", || open("Four things"), Here(|| is_open("Four things")), Main),
        ("photos", || open("winter menu"), Late(|| is_open("winter menu") && photos() > 1), Main),
        ("code", || open("Harbor Bank"), Here(|| code().is_some()), Nothing),
        ("code copied", || tap_all(code()), Here(|| copied() == "482913"), Main),
        ("everybody", || { open("front door"); crate::later(1_200, || tap_all(spot(|press| matches!(press, Press::To(_))))); }, Here(|| people().1 && people().0 > 5), Main),
        ("everybody closes", || tap_all(spot(|press| matches!(press, Press::To(_)))), Here(|| !people().1), Nothing),
        ("everybody opens again", || { burst("everybody"); tap_all(spot(|press| matches!(press, Press::To(_)))); }, Here(|| people().1), Main),
        ("invitation", || open("Invitation"), Here(|| coming().is_some()), Main),
        ("conversation", || open("olive oil"), Here(|| is_open("olive oil")), Main),
        ("folders", || with_window(|w| w.places.choose(START)), Here(|| true), Nothing),
        ("folders come out", || { burst("folders"); with_window(|w| w.places.choose(first())); }, Here(|| unfolded().is_some_and(|folders| folders > 3)), Main),
        ("folders of another one", || { burst("other"); with_window(|w| w.places.choose(Place { account: Some(1), ..START })); }, Here(|| unfolded().is_some_and(|folders| folders > 3)), Main),
        ("folders go back", || { burst("back"); with_window(|w| w.places.choose(Place { account: Some(1), ..START })); }, Here(|| unfolded() == Some(0)), Nothing),
        ("folders are away", || { all_mail(); open("olive oil"); }, Here(|| is_open("olive oil")), Nothing),
        ("swipe", || with_window(|w| w.list.pulled(3, 125.0)), Here(|| true), Main),
        ("swipe back", || with_window(|w| w.list.pulled(3, -125.0)), Here(|| true), Nothing),
        ("find", || { open("Thursday"); keys::run(What::Deed(Deed::Find)); typed("the"); }, Here(|| is_open("Thursday")), Main),
        ("find ends", || reader::with_front(|reader| reader.stop_seeking()), Here(|| true), Nothing),

        ("draft notes", || { open("Thursday"); answer(NOTES); }, Here(other), Front),
        ("draft notes in a small window", || small(true), Here(|| true), Front),
        ("draft in a large window", || small(false), Here(|| true), Nothing),
        ("draft to a chosen person", || composer::choose_people(true), Here(|| true), Front),
        ("draft to a second person", || { composer::write_person(true); typed("mi"); }, Here(|| true), Front),
        ("draft to two people", || { composer::write_person(false); composer::write_person(true); typed("mark@harborgoods.example"); typed(","); }, Here(|| true), Front),
        ("draft to one person again", || composer::write_person(false), Here(|| true), Nothing),
        ("draft to nobody chosen", || { println!("recipients: {}", crate::capsule::known()); composer::choose_people(false); }, Here(|| true), Nothing),
        ("draft writes", || press("Draft Reply"), Late(|| { let (text, writes) = composer::in_front(); !writes || !text.contains(NOTES) }), Front),
        ("draft done", || (), Late(|| drafted("Laura")), Front),
        ("draft done in a small window", || small(true), Here(|| true), Front),
        ("draft in a large window again", || small(false), Here(|| true), Nothing),
        ("draft kept", shut, Here(|| spot(|press| matches!(press, Press::Discard(_))).is_some()), Main),
        ("draft deleted", || tap_all(spot(|press| matches!(press, Press::Discard(_)))), Here(|| spot(|press| matches!(press, Press::Discard(_))).is_none()), Nothing),
        ("german mail", || open("Messestand"), Here(|| is_open("Messestand")), Nothing),
        ("german notes", || answer("fotos kommen morgen. noch ca 200 prospekte"), Here(other), Front),
        ("german draft", || press("Draft Reply"), Late(|| drafted("Jonas")), Front),
        ("german draft deleted", || press("Delete"), Here(|| !other()), Nothing),

        ("order", || open("Forty more"), Here(|| is_open("Forty more")), Nothing),
        ("send later", || { answer("Hello Bram,\n\nforty more cards, on the same paper as in October, with the soup of the day left blank. They will be with you on Friday.\n\nAna"); press("Send Later"); }, Here(|| sheet().is_some()), Both),
        ("send now", || { shut(); press("Send"); }, Here(|| !other() && undo().is_some()), Main),
        ("sent with a sound", || (), Late(sounds), Nothing),
        ("sent", || (), Gmail(|before, now| sent(now) > sent(before) || sent(now) > 0), Nothing),
        ("remind", || { open("Forty more"); crate::later(600, || crate::deed::run(Deed::Remind, &mails())); }, Here(|| sheet().is_some()), Both),
        ("snooze", || { shut(); open("winter menu"); crate::later(600, || crate::deed::run(Deed::Snooze, &mails())); }, Here(|| is_open("winter menu") && sheet().is_some()), Both),
        ("labels", || { shut(); crate::later(300, || crate::deed::run(Deed::Labels, &mails())); }, Here(|| sheet().is_some()), Both),
        ("labels closed", shut, Here(|| sheet().is_none()), Nothing),

        ("pretender", || first_of("limited"), Here(|| { let mut warns = false; reader::with_front(|reader| warns = reader.paper.warns()); warns }), Main),
        ("borrowed address", || first_of("new bank details"), Here(|| is_open("bank details")), Main),
        ("unsubscribe", || first_of("sow in January"), Here(|| leaves().is_some()), Main),
        ("search", || first_of("invoice"), Here(|| is_open("nvoice")), Main),
        ("the file is found", || with_window(|w| w.header.search("moored")), Late(|| { let mut found = false; with_window(|w| found = w.list.holding("marina").is_some()); found }), Nothing),
        ("search in a file", || click(0, Held::empty()), Here(|| is_open("marina")), Main),

        ("subscriptions", || with_window(|w| { w.header.search(""); w.places.choose(Place { account: None, folder: Folder::Subscriptions }); }), Here(|| crate::subs::ring(3).is_some()), Main),
        ("auto-read", || tap_all(crate::subs::unread()), Here(|| true), Main),
        ("two of them", || { crate::toast::hide(); tap_all(crate::subs::ring(1)); tap_all(crate::subs::ring(3)); }, Here(|| crate::subs::picked() == 2), Main),
        ("unsubscribe from both", || tap_all(crate::subs::above("Unsubscribe")), Here(|| sheet().is_some()), Both),
        ("how it went", answer_first, Late(|| crate::subs::above("Done").is_some()), Main),

        ("rule", || {
            all_mail();
            settings::change(|settings| settings.rules = vec![Rule { title: "Bills from the printer".into(), from: "jobs@northlane.example".into(), words: "invoice".into(), flag: true, label: "Invoices".into(), ..Rule::default() }]);
            page(Tab::Rules);
        }, Here(other), Front),
        ("signature", || page(Tab::Signatures), Here(other), Front),
        ("templates", || page(Tab::Templates), Here(other), Front),
        ("shortcuts", || page(Tab::Shortcuts), Here(other), Front),
        ("muted", || { settings::change(|settings| settings.muted = vec!["club@cinemaclub.example".into()]); page(Tab::Notifications); }, Here(other), Front),
        ("accounts", || page(Tab::Accounts), Here(other), Front),
        ("number on the icon", numbers, Here(|| true), Nothing),
        ("appearance", || page(Tab::Appearance), Here(other), Front),
        ("settings closed", shut, Here(|| !other()), Nothing),
        ("add an account", crate::welcome::open, Here(crate::welcome::is_open), Front),
        ("mail of another app", || {
            crate::welcome::done();
            let file = std::env::temp_dir().join("Letters 2018.mbox");
            let letter = |n: u32| format!("From x\nMessage-ID: <letter{n}@mail.example>\nFrom: Marta Lind <marta.lind@mail.example>\nDate: Tue, {n} May 2018 09:30:00 +0200\nSubject: Letter {n} from Lisbon\n\nThe tram still stops at our door.\n\n");
            if std::fs::write(&file, (1..=9).map(letter).collect::<String>()).is_ok() {
                crate::import::look(vec![file]);
            }
        }, Here(|| front().is_some_and(|window| window.sheetParent().is_some())), Both),

        ("under the list", || { shut(); all_mail(); prefs::choose(|settings| settings.reading_pane = "bottom".into()); open("winter menu"); }, Here(|| is_open("winter menu")), Main),
        ("over the list", || { prefs::choose(|settings| settings.reading_pane = "off".into()); with_window(|w| _ = w.back_to_list()); open("olive oil"); }, Here(|| is_open("olive oil")), Main),
        ("larger", || { prefs::choose(|settings| (settings.reading_pane, settings.zoom) = ("right".into(), 130)); open("olive oil"); }, Here(|| is_open("olive oil")), Main),
        ("each mail for itself", || { prefs::choose(|settings| (settings.zoom, settings.conversations) = (100, false)); open("olive oil"); }, Here(|| is_open("olive oil")), Main),
        ("conversations again", || prefs::choose(|settings| settings.conversations = true), Here(|| true), Nothing),

        ("paper", || { shut(); all_mail(); style("paper"); open("olive oil"); }, Here(|| is_open("olive oil")), Main),
        ("paper letter", || open("Four things"), Here(|| is_open("Four things")), Main),
        ("paper photos", || open("winter menu"), Late(|| is_open("winter menu") && photos() > 1), Main),
        ("paper everybody", || { open("front door"); crate::later(1_200, || tap_all(spot(|press| matches!(press, Press::To(_))))); }, Here(|| people().1 && people().0 > 5), Main),
        ("paper quoted text", || { crate::fold::hold(Some(0.08)); tap_all(spot(|press| matches!(press, Press::Older(_)))); }, Here(|| folds().0 == Some(false)), Main),
        ("paper quoted text is out", || { crate::fold::hold(None); reader::with_front(|reader| reader.paper.arrive()); }, Here(|| true), Main),
        ("paper swipe", || with_window(|w| w.list.pulled(3, 125.0)), Here(|| true), Main),
        ("paper swipe back", || with_window(|w| w.list.pulled(3, -125.0)), Here(|| true), Nothing),
        ("paper writing", || { open("Thursday"); answer(NOTES); }, Here(other), Front),
        ("paper several people", || composer::choose_people(true), Here(|| true), Front),
        ("paper original comes out", || { composer::choose_people(false); crate::fold::hold(Some(0.06)); older("Show Original Message"); }, Here(|| older_says("Hide Original Message")), Front),
        ("paper original", || { crate::fold::hold(None); composer::arrive(); }, Here(|| older_says("Edit")), Front),
        ("paper original goes back", || older("Hide Original Message"), Here(|| older_says("Show Original Message")), Front),
        ("paper writing ends", || press("Delete"), Here(|| !other()), Nothing),
        ("paper subscriptions", || with_window(|w| w.places.choose(Place { account: None, folder: Folder::Subscriptions })), Here(|| crate::subs::ring(3).is_some()), Main),
        ("paper nothing", || with_window(|w| w.places.choose(Place { account: None, folder: Folder::Trash })), Here(|| crate::blank::is_shown()), Main),
        ("paper settings", || page(Tab::Appearance), Here(other), Front),
        ("paper under the list", || { shut(); all_mail(); prefs::choose(|settings| settings.reading_pane = "bottom".into()); open("winter menu"); }, Here(|| is_open("winter menu")), Main),
        ("paper over the list", || { prefs::choose(|settings| settings.reading_pane = "off".into()); with_window(|w| _ = w.back_to_list()); open("olive oil"); }, Here(|| is_open("olive oil")), Main),
        ("paper list alone", || with_window(|w| _ = w.back_to_list()), Here(|| true), Main),
        ("paper large", || { prefs::choose(|settings| (settings.reading_pane, settings.zoom) = ("right".into(), 130)); open("olive oil"); }, Here(|| is_open("olive oil")), Main),
        ("paper dark", || { prefs::choose(|settings| settings.zoom = 100); theme("dark"); open("olive oil"); }, Here(|| crate::draw::themed(|t| t.dark && t.paper) && is_open("olive oil")), Main),
        ("paper dark writing", || { open("Thursday"); answer(NOTES); }, Here(other), Front),
        ("classic again", || { press("Delete"); theme("light"); style("classic"); crate::later(500, || open("olive oil")); }, Here(|| !other() && crate::draw::themed(|t| !t.dark && !t.paper) && is_open("olive oil")), Main),

        ("look classic under the list", || as_one("classic", "light", "bottom", 100, false), Here(|| is_open("winter menu")), Main),
        ("look classic over the list", || as_one("classic", "light", "off", 100, false), Here(|| is_open("winter menu")), Main),
        ("look classic dark under the list", || as_one("classic", "dark", "bottom", 100, false), Here(|| is_open("winter menu")), Main),
        ("look classic dark over the list", || as_one("classic", "dark", "off", 100, false), Here(|| is_open("winter menu")), Main),
        ("look classic largest", || as_one("classic", "light", "right", 150, false), Here(|| is_open("winter menu")), Main),
        ("look classic smallest window", || as_one("classic", "light", "right", 100, true), Here(|| is_open("winter menu")), Main),
        ("look classic smallest under the list", || as_one("classic", "light", "bottom", 100, true), Here(|| is_open("winter menu")), Main),
        ("look classic smallest and largest", || as_one("classic", "dark", "right", 150, true), Here(|| is_open("winter menu")), Main),
        ("look paper dark under the list", || as_one("paper", "dark", "bottom", 100, false), Here(|| is_open("winter menu")), Main),
        ("look paper dark over the list", || as_one("paper", "dark", "off", 100, false), Here(|| is_open("winter menu")), Main),
        ("look paper largest", || as_one("paper", "light", "right", 150, false), Here(|| is_open("winter menu")), Main),
        ("look paper smallest window", || as_one("paper", "light", "right", 100, true), Here(|| is_open("winter menu")), Main),
        ("look paper smallest and largest", || as_one("paper", "dark", "right", 150, true), Here(|| is_open("winter menu")), Main),
        ("look classic list alone", || { as_one("classic", "light", "off", 100, false); crate::later(300, || with_window(|w| _ = w.back_to_list())); }, Here(|| true), Main),
        ("look smallest with everybody", || { as_one("classic", "light", "right", 100, true); open("front door"); crate::later(1_200, || tap_all(spot(|press| matches!(press, Press::To(_))))); }, Here(|| people().1), Main),
        ("look smallest with a code", || open("Harbor Bank"), Here(|| code().is_some()), Main),
        ("look smallest with an invitation", || open("Invitation"), Here(|| coming().is_some()), Main),
        ("look smallest with an answer", || open("olive oil"), Here(|| is_open("olive oil")), Main),
        ("look smallest with a warning", || first_of("limited"), Here(|| is_open("limited")), Main),
        ("look smallest with a letter", || first_of("sow in January"), Here(|| is_open("January")), Main),
        ("look as before", || { as_one("classic", "light", "right", 100, false); open("olive oil"); }, Here(|| is_open("olive oil")), Nothing),

        ("sign in", crate::welcome::open, Here(crate::welcome::is_tidy), Front),
        ("sign in with IMAP shut", || crate::welcome::refused("ana@outlook.com", &Why::Closed("User is authenticated but not connected.".into())), Here(crate::welcome::is_tidy), Front),
        ("sign in one of two ways", || crate::welcome::refused("ana@outlook.com", &Why::Microsoft), Here(crate::welcome::is_tidy), Front),
        ("sign in with no mailbox", || crate::welcome::refused("ana@studionorte.example", &Why::Homeless("The mailbox is either inactive, soft-deleted, or is hosted on-premise.".into())), Here(crate::welcome::is_tidy), Front),
        ("sign in at Google", || crate::welcome::refused("ana@gmail.com", &Why::Google), Here(crate::welcome::is_tidy), Front),
        ("sign in with servers", || crate::welcome::press("Enter Server Settings"), Here(crate::welcome::is_tidy), Front),
        ("sign in with an address", || crate::welcome::typed("ana@icloud.com"), Here(crate::welcome::is_tidy), Front),
        ("sign in refused", || crate::welcome::refused("ana@icloud.com", &Why::Refused("iCloud".into(), "Authentication failed".into())), Here(crate::welcome::is_tidy), Front),
        ("sign in refused at length", || crate::welcome::refused("ana@studionorte.example", &Why::Refused("studionorte.example".into(), "Please log in via your web browser: https://support.studionorte.example/mail/accounts/answer/78754 (Failure). Your account may be locked after too many attempts.".into())), Here(crate::welcome::is_tidy), Front),
        ("notifications offered", || crate::welcome::offer(true), Here(crate::welcome::is_tidy), Both),
        ("notifications asked", crate::welcome::show_asked, Here(crate::welcome::is_tidy), Both),
        ("notifications off", || crate::welcome::offer(false), Here(crate::welcome::is_tidy), Both),
        ("sign in dark", || { crate::welcome::done(); theme("dark"); crate::welcome::open(); }, Here(crate::welcome::is_tidy), Front),
        ("sign in dark one of two ways", || crate::welcome::refused("ana@outlook.com", &Why::Microsoft), Here(crate::welcome::is_tidy), Front),
        ("notifications offered in the dark", || crate::welcome::offer(true), Here(crate::welcome::is_tidy), Both),
        ("sign in done", || { crate::welcome::done(); theme("light"); }, Here(|| !crate::welcome::is_open()), Nothing),

        ("not sent", || { open("Notes from Monday"); answer("The last page goes to refused.example on Wednesday."); press("Send"); }, Late(|| sheet().is_some()), Both),
        ("not sent, in the sidebar", || { shut(); crate::later(400, shut); }, Late(|| foot().is_some() && !other()), Main),
        ("thrown away", || { with_window(|w| w.foot.press()); crate::later(600, || { shut(); crate::later(400, || press("Delete")); }); }, Late(|| !other() && foot().is_none()), Nothing),

        ("update", || { open("Four things"); crate::offer(env!("CARGO_PKG_VERSION")); crate::update::say_ready(env!("CARGO_PKG_VERSION")); }, Here(|| crate::toast::window().is_some()), Main),
        ("dark window", || { theme("dark"); crate::toast::hide(); open("Four things"); }, Here(|| crate::draw::themed(|t| t.dark) && is_open("Four things")), Main),
        ("dark photos", || open("winter menu"), Late(|| is_open("winter menu") && photos() > 1), Main),
        ("dark draft notes", || { open("Thursday"); answer(NOTES); }, Here(other), Front),
        ("dark draft done", || press("Draft Reply"), Late(|| drafted("Laura")), Front),
    ]
}
