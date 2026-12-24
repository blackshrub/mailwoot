//! The code that a mail brings to sign in with, so that one press copies it. It is found on this Mac, by the words around it.

/// What such a code is called.
const CALLED: [&str; 70] = [
    "code", "codes", "passcode", "otp", "one-time password", "pin", "kode", "sandi sekali pakai", "código", "codigo", "codice", "code de vérification", "bestätigungscode", "sicherheitscode", "verifizierungscode",
    "einmalcode", "anmeldecode", "verificatiecode", "beveiligingscode", "inlogcode", "kod", "kód", "koodi", "engangskode", "verifieringskod", "код", "κωδικός", "mã", "รหัส", "รหัสผ่าน", "رمز", "कोड", "קוד",
    "验证码", "驗證碼", "校验码", "动态码", "確認コード", "認証コード", "コード", "인증번호", "인증 코드", "인증코드", "보안 코드", "ワンタイムパスワード", "verifikasi", "verification number", "einmalpasswort",
    "kodu", "kodem", "kodunuz", "kódu", "kódem", "kódja", "koden", "codul", "koodin", "koodia", "vahvistuskoodi", "kertakäyttökoodi",
    "hasło jednorazowe", "коду", "кода", "κωδικό", "الرمز", "رمزك", "كود", "הקוד", "קוד האימות", "ओटीपी",
];
/// These show that the code is there to let somebody in.
const LETS_IN: [&str; 105] = [
    "verif", "sign in", "sign-in", "signin", "signing in", "sign up", "log in", "log-in", "login", "logging in", "authentic", "one-time", "one time", "otp", "passcode", "security code", "confirm", "two-factor", "2-step", "2fa",
    "masuk", "sekali pakai", "autentik", "konfirmasi", "keamanan", "iniciar sesi", "inicio de sesi", "acceso", "confirma", "connexion", "connecter", "sécurité", "anmeld", "bestätig", "sicherheit", "einmal", "accesso", "accedi",
    "inlog", "aanmeld", "bevestig", "entrar", "acesso", "logga in", "logg inn", "войти", "входа", "подтвержд", "xác", "验证", "驗證", "登录", "登入", "認証", "確認", "ログイン", "인증", "로그인",
    "zalog", "logowan", "weryfik", "potwierd", "jednoraz", "přihl", "ověř", "potvrz", "jednoráz", "prihl", "overen", "kirjaut", "vahvist",
    "kertakäyt", "bejelentkez", "megerősít", "ellenőrz", "autentific", "giriş", "doğrula", "tek kullanım", "log ind", "bekræft", "bekreft",
    "engangs", "увійти", "входу", "підтвердж", "одноразов", "συνδεθ", "σύνδεσ", "επαλήθευσ", "επιβεβαί", "الدخول", "تحقق", "تأكيد", "התחבר", "כניס",
    "להיכנס", "אימות", "लॉगिन", "लॉग इन", "साइन इन", "सत्याप", "เข้าสู่ระบบ", "ยืนยัน", "ครั้งเดียว",
];
/// Around a code of a shop, a parcel or a place.
const OTHER: [&str; 71] = [
    "promo", "discount", "coupon", "voucher", "diskon", "potongan", "% off", "checkout", "referral", "gift card", "zip code", "postal code", "postcode", "kode pos", "area code", "country code", "error code", "source code", "tracking",
    "resi", "qr code", "kode qr", "swift", "bank code", "kode bank", "kode unik", "booking", "kode barang", "product code", "item code", "dress code", "code of", "rabatt", "gutschein", "descuento", "réduction", "invoice", "order number",
    "order no", "nomor pesanan", "case number", "ticket number", "meeting id", "building code",
    "rabat ", "rabatow", "przesyłk", "pocztow", "slev", "zásilk", "psč", "alennus", "postinumero", "indirim", "kupon", "kargo", "έκπτωσ", "κουπόνι",
    "خصم", "قسيمة", "شحن", "הנחה", "קופון", "משלוח", "छूट", "कूपन", "ส่วนลด", "คูปอง", "скидк", "промокод", "знижк",
];
const MONEY: [&str; 12] = ["rp", "idr", "usd", "eur", "gbp", "sgd", "$", "€", "£", "¥", "₹", "no"];

fn lower(text: &[char]) -> Vec<char> {
    text.iter().map(|c| c.to_lowercase().next().unwrap_or(*c)).collect()
}

/// Where a word starts and ends. A word in an alphabet with spaces has to stand alone when `alone` is set.
fn places<'a>(text: &'a [char], word: &str, alone: bool) -> impl Iterator<Item = (usize, usize)> + 'a {
    let word: Vec<char> = word.chars().collect();
    let alone = alone && word[0] < '\u{0e00}';
    (0..(text.len() + 1).saturating_sub(word.len())).filter_map(move |at| {
        let end = at + word.len();
        let whole = |c: Option<&char>| c.is_none_or(|c| !c.is_alphanumeric());
        (text[at..end] == word[..] && (!alone || whole(at.checked_sub(1).and_then(|n| text.get(n))) && whole(text.get(end)))).then_some((at, end))
    })
}

/// Whether these few words are worth a look at the whole mail.
pub fn may(words: &str) -> bool {
    let words = lower(&words.chars().collect::<Vec<_>>());
    CALLED.iter().any(|word| places(&words, word, true).next().is_some())
}

/// Something that can be a code: where it starts and ends, and what is copied of it.
fn candidates(text: &[char], low: &[char]) -> Vec<(usize, usize, String)> {
    let is = |at: usize, fits: fn(&char) -> bool| text.get(at).is_some_and(fits);
    let sign = |c: &char| c.is_ascii_alphanumeric();
    let mut runs: Vec<(usize, usize)> = vec![];
    let mut at = 0;
    while at < text.len() {
        let end = text[at..].iter().position(|c| !sign(c)).map_or(text.len(), |long| at + long);
        if end > at {
            runs.push((at, end));
        }
        at = end + 1;
    }
    let digits = |(from, to): (usize, usize)| text[from..to].iter().all(char::is_ascii_digit);
    let mut found = vec![];
    let mut n = 0;
    while n < runs.len() {
        // "482 913", "482-913" and "4 8 2 9 1 3" are one code each.
        let long = runs[n].1 - runs[n].0;
        let mut last = n;
        if digits(runs[n]) && long <= 4 {
            while runs.get(last + 1).is_some_and(|next| next.0 == runs[last].1 + 1 && [' ', '-'].contains(&text[runs[last].1]) && digits(*next) && next.1 - next.0 == long) {
                last += 1;
            }
        }
        // "K7F-3QX" is one too, and is copied as it stands there.
        let dashed = last == n && (3..=5).contains(&long) && text.get(runs[n].1) == Some(&'-') && runs.get(n + 1).is_some_and(|next| next.0 == runs[n].1 + 1 && next.1 - next.0 == long);
        last += usize::from(dashed);
        let parts = last - n + 1;
        let (from, to) = (runs[n].0, runs[last].1);
        n = last + 1;
        let code: String = text[from..to].iter().filter(|c| sign(c) || dashed).collect();
        let fits = if code.bytes().all(|c| c.is_ascii_digit()) {
            match parts {
                1 => (4..=8).contains(&code.len()),
                2 => long >= 3,
                _ => long == 1 && (4..=8).contains(&parts),
            }
        } else {
            (5..=10).contains(&code.len()) && code.bytes().any(|c| c.is_ascii_digit()) && !code.bytes().any(|c| c.is_ascii_lowercase())
        };
        let before = from.checked_sub(1).map(|at| text[at]);
        // Google writes "G-" before the digits and has it in the field already.
        let google = from >= 2 && low[from - 2..from] == ['g', '-'] && (from == 2 || !sign(&text[from - 3]));
        let joined = !google && before.is_some_and(|c| c.is_alphabetic() && c < '\u{0e00}' || "#+./,=@&-_$€£¥₹?%".contains(c));
        let goes_on = is(to, |c| "%@_=/&".contains(*c)) || is(to, |c| ".,:-'".contains(*c)) && is(to + 1, char::is_ascii_alphanumeric) || is(to, |c| c.is_alphabetic() && *c < '\u{0e00}');
        let word: String = low[..from].iter().rev().skip_while(|c| c.is_whitespace() || **c == '.').take_while(|c| !c.is_whitespace()).collect::<Vec<_>>().into_iter().rev().collect();
        if fits && !joined && !goes_on && !MONEY.contains(&word.as_str()) {
            found.push((from, to, code));
        }
    }
    found
}

pub fn find(subject: &str, text: &str) -> Option<String> {
    let all = format!("{subject} . {text}");
    let text: Vec<char> = all.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(6000).collect();
    let low = lower(&text);
    let called: Vec<(usize, usize)> = CALLED.iter().flat_map(|word| places(&low, word, true)).collect();
    if called.is_empty() {
        return None;
    }
    let near = |words: &[&str], from: usize, to: usize, far: usize| {
        let around = &low[from.saturating_sub(far)..(to + far).min(low.len())];
        words.iter().any(|word| places(around, word, false).next().is_some())
    };
    candidates(&text, &low).into_iter().filter_map(|(from, to, code)| {
        let far = called.iter().filter_map(|word| {
            // Before the code the word may stand a sentence away, after it only in the same one.
            if word.1 <= from { Some(from - word.1).filter(|far| *far <= 120) } else { word.0.checked_sub(to).filter(|far| *far <= 40) }
        }).min()?;
        let is_year = code.len() == 4 && (1900..2100).contains(&code.parse().unwrap_or(0));
        (!(is_year && far > 4) && !near(&OTHER, from, to, 60) && near(&LETS_IN, from, to, 200)).then_some((far, code))
    }).min_by_key(|(far, _)| *far).map(|(_, code)| code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_code_that_lets_somebody_in() {
        for (subject, text, code) in [
            ("Your verification code", "Hello, Your code is 482913. It expires in 10 minutes.", "482913"),
            ("482913 is your Harbor code", "Enter it to sign in.", "482913"),
            ("Sign in to Harbor", "Use this code to finish signing in. If you did not ask for it, somebody may know your password. 482 913 It is valid until 2026.", "482913"),
            ("Google Verification Code", "G-482913 is your Google verification code.", "482913"),
            ("Your login code", "Enter the code K7F-3QX on the page where you started.", "K7F-3QX"),
            ("Steam Guard", "The login code you need: 4QX7K", "4QX7K"),
            ("Kode OTP Anda", "Jangan berikan kode ini kepada siapa pun. Kode verifikasi: 0713", "0713"),
            ("Masuk ke akun Anda", "Pakai kode 4 8 2 9 1 3 untuk masuk.", "482913"),
            ("Ihr Bestätigungscode", "Ihr Bestätigungscode lautet 551204.", "551204"),
            ("Tu código de verificación", "El código es 90817. Llámanos al +34 600 123 456.", "90817"),
            ("验证码", "您的验证码是482913，请勿泄露。", "482913"),
            ("認証コード", "認証コード：551204", "551204"),
            ("Kod logowania", "Twój kod to 551204. Wpisz go, aby się zalogować.", "551204"),
            ("Ověřovací kód", "Pro přihlášení zadejte kód 482913.", "482913"),
            ("Vahvistuskoodi", "Kirjautumisen koodi on 90817.", "90817"),
            ("Doğrulama kodunuz", "Giriş yapmak için kodunuz: 551204", "551204"),
            ("Κωδικός επαλήθευσης", "Ο κωδικός για τη σύνδεσή σας είναι 482913.", "482913"),
            ("Код підтвердження", "Щоб увійти, введіть код 551204.", "551204"),
            ("رمز التحقق", "رمز تسجيل الدخول الخاص بك هو 482913.", "482913"),
            ("קוד אימות", "הקוד שלך לכניסה הוא 551204.", "551204"),
            ("सत्यापन कोड", "लॉगिन के लिए आपका कोड 482913 है।", "482913"),
            ("รหัสยืนยัน", "รหัสสำหรับเข้าสู่ระบบของคุณคือ 551204", "551204"),
            ("Security alert", "On 12 December 2026 at 10:24 somebody asked for a code. Verification code: 20264", "20264"),
        ] {
            assert!(may(&format!("{subject} {text}")), "{subject}");
            assert_eq!(find(subject, text).as_deref(), Some(code), "{subject}: {text}");
        }
    }

    #[test]
    fn takes_nothing_else_for_a_code() {
        for (subject, text) in [
            ("Invoice 482913", "Please pay Rp 1.250.000 before 24 December 2026."),
            ("20% off this week", "Use code SAVE20 at checkout. Log in to see your price."),
            ("Diskon untuk Anda", "Pakai kode promo HEMAT25 saat masuk ke aplikasi."),
            ("Your parcel", "Tracking code 48291377. Sign in to follow it."),
            ("Rabat na święta", "Użyj kodu 482913 i odbierz rabat 20%. Zaloguj się, aby zobaczyć ceny."),
            ("Sleva pro vás", "Slevový kód 482913 platí do neděle. Přihlaste se."),
            ("İndirim", "İndirim kodu 551204. Giriş yapın."),
            ("خصم لك", "رمز الخصم 482913. سجّل الدخول الآن."),
            ("ส่วนลดพิเศษ", "รหัสส่วนลด 551204 เข้าสู่ระบบเพื่อใช้งาน"),
            ("Lunch", "The zip code is 90210, and the gate opens at 1230."),
            ("Re: source code review", "The source code has 4821 lines, please verify them."),
            ("Kode unik", "Transfer Rp 150.123 dengan kode unik 0123 untuk konfirmasi."),
            ("Your verification code", "Open the app to see your code. It was made in 2026."),
            ("Meeting", "We meet at 1430 in room 2204."),
            ("New sign-in", "Somebody signed in from 203.0.113.7 on 12/12/2026."),
        ] {
            assert_eq!(find(subject, text), None, "{subject}: {text}");
        }
    }
}
