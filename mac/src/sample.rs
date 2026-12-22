//! Invented mail for trying the window before the engine is connected. No real person, company or address is in here.

pub const CONVERSATIONS: usize = 230_000;

pub struct Account {
    pub name: &'static str,
    pub color: u32,
    pub unread: u32,
}

const fn account(name: &'static str, color: u32, unread: u32) -> Account {
    Account { name, color, unread }
}

pub const ACCOUNTS: [Account; 21] = [
    account("Kantor Utama", 0xa1887f, 2), account("keuangan@contoh-satu.example", 0x6d4c41, 0), account("Rapat dan Jadwal", 0xffcc80, 0),
    account("pesanan@contoh-dua.example", 0xfb8c00, 1), account("Gudang Selatan", 0xfff59d, 0), account("pengiriman@contoh-dua.example", 0xfdd835, 0),
    account("Panitia Bazar", 0xc5e1a5, 0), account("info@contoh-tiga.example", 0x43a047, 1), account("Belanja Bulanan", 0x80deea, 0),
    account("arsip@contoh-tiga.example", 0x00acc1, 0), account("Tim Desain", 0xb3e5fc, 0), account("Pribadi", 0x1e88e5, 1),
    account("Kelas Memasak", 0x9fa8da, 0), account("undangan@contoh-empat.example", 0x3949ab, 0), account("Toko Buku", 0xce93d8, 0),
    account("servis@contoh-empat.example", 0x8e24aa, 0), account("Komunitas Sepeda", 0xf48fb1, 0), account("Pajak", 0xec407a, 3),
    account("lamaran@contoh-lima.example", 0xef9a9a, 0), account("Langganan", 0xe53935, 0), account("Cadangan", 0xb0bec5, 0),
];

/// This account shows its folders.
pub const OPEN_ACCOUNT: usize = 17;

const PEOPLE: [&str; 16] = [
    "Ratna Puspitasari", "Bagas Wirawan", "PT Contoh Kemasan", "Nadia Kusumawardhani", "Toko Rempah Contoh", "Yohanes Pradipta",
    "Laras Setyaningrum", "Buletin Contoh Mingguan", "Dimas Aryaputra", "Sekretariat Contoh", "Mira Anggraini", "CV Contoh Cetak",
    "Galih Nugroho", "Layanan Pelanggan Contoh", "Intan Maharani", "Percetakan Contoh Jaya",
];
const SUBJECTS: [&str; 14] = [
    "Penawaran harga botol kaca 100 ml", "Re: Jadwal rapat hari Kamis", "Invoice bulan Desember", "Foto acara kemarin",
    "Your order has been shipped", "Konfirmasi pembayaran termin kedua", "Revisi desain label kemasan versi tiga",
    "Undangan makan malam akhir tahun bersama keluarga besar", "Weekly newsletter: ten recipes for the rainy season",
    "Permintaan sampel tutup pump", "Re: Re: Ukuran dus untuk pengiriman luar pulau", "Laporan stok gudang", "Meeting notes and next steps",
    "Pengingat perpanjangan langganan",
];
const PREVIEWS: [&str; 8] = [
    "Selamat siang, terima kasih untuk pesanannya. Terlampir rincian harga untuk jumlah seribu, tiga ribu, dan lima ribu buah. Harga sudah termasuk pengiriman ke gudang, dan berlaku sampai akhir bulan ini. Kalau ada yang ingin diubah, balas saja email ini.",
    "Rapatnya saya geser ke pukul dua siang karena ruangan dipakai sampai makan siang. Mohon bawa contoh warna yang kemarin dan daftar pertanyaan dari tim gudang supaya bisa langsung diputuskan.",
    "Thank you for shopping with us. Your parcel left our warehouse this morning and should arrive within three working days. You can follow it with the number below or write to us when something is missing.",
    "Terlampir invoice nomor 0231 untuk pekerjaan bulan ini. Pembayaran paling lambat tanggal dua puluh delapan. Mohon kirim bukti transfer ke alamat ini setelah selesai.",
    "Halo, ini foto-fotonya. Yang nomor empat dan tujuh paling bagus untuk dicetak. Sisanya saya simpan di folder bersama, silakan dipilih sendiri.",
    "Desain versi tiga sudah memakai huruf yang lebih besar dan warna hijau yang lebih gelap. Tolong dicek lagi ejaan di bagian belakang sebelum naik cetak besok pagi.",
    "This week: a simple soup, three ways to keep herbs fresh, and a cake that needs no oven. Read on for the full list and the answers to last week's questions from our readers.",
    "Stok tutup putih tinggal dua dus. Kalau pesanan minggu depan jadi, kita perlu tambah sebelum hari Rabu supaya tidak terlambat dikirim.",
];
const FILES: [(Kind, &str); 7] = [
    (Kind::Pdf, "Penawaran-0231.pdf"), (Kind::Doc, "Notulen rapat.docx"), (Kind::Sheet, "Stok gudang Desember.xlsx"),
    (Kind::Picture, "IMG_0412.jpg"), (Kind::Pdf, "Invoice.pdf"), (Kind::Other, "desain-label-v3.ai"), (Kind::Doc, "Surat jalan.docx"),
];
/// The top colours of the round pictures with an initial. The lower one is the same mix towards blue.
const DISCS: [(u32, u32); 6] =
    [(0xb84cf7, 0x5856d6), (0xff9f5a, 0xf2604b), (0x5ad1c8, 0x2a8fd0), (0xff7eb0, 0xc94fd0), (0x8fd16a, 0x36a372), (0x6fb7ff, 0x3f6ee8)];

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Pdf,
    Doc,
    Sheet,
    Picture,
    Other,
}

pub struct Mail {
    pub from: &'static str,
    pub count: usize,
    pub subject: &'static str,
    pub preview: &'static str,
    pub time: String,
    pub unread: bool,
    pub color: u32,
    pub disc: (u32, u32),
    pub files: &'static [(Kind, &'static str)],
}

/// A fixed, well spread number for a conversation, so that the same mail always looks the same.
fn mix(n: usize, salt: u64) -> usize {
    let mut x = (n as u64 + 1).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ salt.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x ^= x >> 29;
    x = x.wrapping_mul(0x94d0_49bb_1331_11eb);
    (x ^ x >> 32) as usize
}

pub fn has_files(n: usize) -> bool {
    mix(n, 7) % 10 < 3
}

pub fn mail(n: usize) -> Mail {
    let person = mix(n, 1) % PEOPLE.len();
    let first = mix(n, 5) % (FILES.len() - 1);
    let files = if has_files(n) { &FILES[first..first + 1 + mix(n, 6) % 2] } else { &[] };
    let time = if n < 60 {
        let minute = 11 * 60 + 58 - n * 9;
        format!("{:02}:{:02}", minute / 60, minute % 60)
    } else {
        let day = n / 60 + 6;
        format!("{:02}/{:02}/{:02}", 28 - day % 28, 12 - day / 28 % 12, 26 - (day / 336).min(26))
    };
    Mail {
        from: PEOPLE[person],
        count: if mix(n, 8) % 4 == 0 { 2 + mix(n, 9) % 9 } else { 1 },
        subject: SUBJECTS[mix(n, 2) % SUBJECTS.len()],
        preview: PREVIEWS[mix(n, 3) % PREVIEWS.len()],
        time,
        unread: n < 40 && mix(n, 4) % 5 == 0,
        color: ACCOUNTS[mix(n, 10) % ACCOUNTS.len()].color,
        disc: DISCS[person % DISCS.len()],
        files,
    }
}

/// The text of a mail: plain, simple HTML, or a newsletter made of tables and pictures.
pub fn body(n: usize) -> String {
    let m = mail(n);
    let text = m.preview;
    match mix(n, 11) % 3 {
        0 => format!("<div>{}</div>", format!("{text}<br><br>").repeat(3)),
        1 => format!(
            "<div style=\"font-family:Helvetica;font-size:14px;line-height:1.5\"><p>Halo,</p><p>{text}</p><ul><li>{}</li><li>{}</li></ul>\
             <p>{text}</p><p>Salam,<br><b>{}</b></p><blockquote style=\"border-left:2px solid #ccc;margin:0;padding-left:12px;color:#666\">{}</blockquote></div>",
            SUBJECTS[mix(n, 12) % SUBJECTS.len()], SUBJECTS[mix(n, 13) % SUBJECTS.len()], m.from, format!("<p>{text}</p>").repeat(4)
        ),
        _ => {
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
                     padding:8px 16px;border-radius:4px;font:600 13px Helvetica;text-decoration:none\">Baca</a></td>{}",
                    SUBJECTS[mix(n, 60 + k) % SUBJECTS.len()], &PREVIEWS[mix(n, 80 + k) % PREVIEWS.len()][..110],
                    if k % 2 == 1 { "</tr><tr>" } else { "" }
                );
            }
            format!(
                "<table width=\"100%\" bgcolor=\"#f3f0ea\" cellpadding=\"0\" cellspacing=\"0\"><tr><td align=\"center\"><table width=\"606\" bgcolor=\"#ffffff\" \
                 cellpadding=\"0\" cellspacing=\"0\"><tr><td colspan=\"2\" style=\"background:#22313f;color:#fff;padding:28px;font:700 26px Georgia\">{}</td></tr>\
                 <tr>{cells}</tr></table></td></tr></table>", m.subject
            )
        }
    }
}
