#!/usr/bin/env python3
"""Makes engine/src/meaning.txt: for each word the words that mean the same, in the same language or the other one.

The search uses it for sentences ("the receipt of the hotel"), so that a mail that says "kuitansi" or "invoice" is found too. It is made once,
here, and the app only looks words up in it: no model runs on anybody's Mac.

    uv venv env && . env/bin/activate
    uv pip install --index-url https://download.pytorch.org/whl/cpu torch
    uv pip install sentence-transformers wordfreq nltk numpy
    for n in 0 1 2 3; do OMP_NUM_THREADS=12 python tools/meaning.py part $n 4 <folder> & done; wait
    OMP_NUM_THREADS=3 python tools/meaning.py join 4 <folder> engine/src/meaning.txt

Model: LaBSE by Google (Apache-2.0). Which words are common in a language: wordfreq (data CC BY-SA 4.0). Which of them are names and stay out:
WordNet (Princeton's licence) and Wordnet Bahasa (MIT), and the names of Mark Kantrowitz, through NLTK.
"""
import sys

import numpy as np

LANGUAGES, COMMON = ["en", "id"], 30_000
# A nearness below this one is chance, and so is one of a word that is not in a dictionary below the other one.
NEAR, SURE, MOST = -0.10, 0.0, 10
# Dates are read as dates, and one day is no other day.
DATES = set("""january february march april may june july august september october november december monday tuesday wednesday thursday friday saturday
    sunday januari februari maret mei juni juli agustus oktober nopember desember senin selasa rabu kamis jumat sabtu minggu ahad one two three four five six seven
    eight nine ten eleven twelve twenty thirty hundred thousand million satu dua tiga empat lima enam tujuh delapan sembilan sepuluh sebelas belas puluh ratus ribu
    juta first second third fourth fifth pertama kedua ketiga keempat kelima today tomorrow yesterday besok kemarin""".split())


# What people look for in their mail and the model does not know well enough, because it saw such words too seldom. Written by hand.
MAIL = """receipt kuitansi kwitansi nota struk|invoice faktur tagihan bill|ticket tiket karcis|booking reservation reservasi pemesanan|order pesanan orderan|refund refunds
    pengembalian reimbursement|meeting rapat pertemuan|schedule jadwal|payment pembayaran|paid lunas dibayar|transfer transferan|salary gaji payslip payroll|tax pajak|insurance asuransi
    |warranty garansi|contract kontrak perjanjian agreement|offer penawaran quotation quote|discount diskon potongan promo|shipping pengiriman delivery shipment|parcel package paket
    |flight penerbangan pesawat|hotel penginapan accommodation|holiday liburan vacation cuti|invitation undangan invite|wedding pernikahan|birthday ultah|password sandi passcode
    |account akun rekening|bank perbankan|subscription langganan berlangganan|report laporan|letter surat|school sekolah|university universitas kampus|doctor dokter|hospital
    klinik clinic|medicine obat|house rumah|rent sewa rental|car mobil|electricity listrik|water pdam|phone telepon handphone|computer komputer laptop|photo foto picture|document dokumen
    |form formulir|signature tandatangan|approval persetujuan|complaint keluhan komplain|question pertanyaan|help bantuan|job lowongan vacancy|interview wawancara|resume lamaran
    |church gereja|family keluarga|office kantor|visa paspor passport|exam ujian|certificate sertifikat|donation donasi sumbangan persembahan|budget anggaran|minutes notulen"""


def common():
    from wordfreq import top_n_list

    lists = [[w for w in top_n_list(name, COMMON * 2) if w.isalpha() and w.isascii() and len(w) > 2 and w not in DATES][:COMMON] for name in LANGUAGES]
    return sorted(set().union(*lists))


def by_hand():
    groups = [group.split() for group in MAIL.split("|")]
    return {word: [other for other in group if other != word] for group in groups for word in group}


def in_dictionary(words):
    import nltk

    for name in ("wordnet", "omw-2.0", "names"):
        nltk.download(name, quiet=True)
    from nltk.corpus import names, wordnet

    first = {name.lower() for name in names.words()}
    # WordNet writes a name with a capital, and "bali" is only there as "Bali".
    malay = {lemma.lower() for lemma in wordnet.all_lemma_names(lang="ind") if lemma[:1].islower()}
    small = lambda word: any(lemma.name().islower() and lemma.name() == word for one in wordnet.synsets(word) for lemma in one.lemmas())


    def is_name(word):
        """"Bali" is an island and nothing else, and "anna" was a coin that nobody writes about."""
        lemmas = [lemma for one in wordnet.synsets(word) for lemma in one.lemmas() if lemma.name().lower() == word]
        little = [lemma for lemma in lemmas if lemma.name().islower()]
        return bool(lemmas) and not little or word in first and not any(lemma.count() for lemma in little)

    return np.array([not is_name(word) and (word in malay or small(word) or any(small(wordnet.morphy(word, kind) or "") for kind in "nvar")) for word in words])


def part(n, count, folder):
    from sentence_transformers import SentenceTransformer

    mine = common()[n::count]
    model = SentenceTransformer("sentence-transformers/LaBSE", device="cpu")
    np.save(f"{folder}/part-{n}.npy", np.asarray(model.encode(mine, batch_size=256, normalize_embeddings=True), dtype=np.float32))


def crowded(rows):
    """How near the nearest ten of each of these words are."""
    np.matmul(at[rows], at.T, out=room[: len(at[rows])])
    here = room[: len(at[rows])]
    here.partition(here.shape[1] - 10, axis=1)
    return here[:, -10:].mean(1)


def nearest(rows):
    """The best of each of these words, with the nearness of each."""
    here = np.matmul(at[rows], at.T, out=room[: len(at[rows])])
    # Some words lie near everything. Nearness counts beside how near the nearest ten are.
    here *= 2
    here -= crowd
    here -= crowd[rows, None]
    best = np.argpartition(here, here.shape[1] - 40, axis=1)[:, -40:]
    return best, np.take_along_axis(here, best, axis=1)


def join(count, folder, out):
    # Eight processes that share the numbers, each with memory of its own that it uses again.
    global at, crowd, room
    from multiprocessing import get_context

    words = common()
    known = in_dictionary(words)
    at = np.empty((len(words), 768), np.float32)
    for n in range(count):
        at[n::count] = np.load(f"{folder}/part-{n}.npy")
    at -= at.mean(0)
    at /= np.linalg.norm(at, axis=1, keepdims=True)
    room = np.empty((256, len(words)), np.float32)
    blocks = [slice(a, a + 256) for a in range(0, len(words), 256)]
    with get_context("fork").Pool(8) as pool:
        crowd = np.concatenate(pool.map(crowded, blocks, chunksize=4))
    with get_context("fork").Pool(8) as pool:
        found = pool.map(nearest, blocks, chunksize=4)
    hand = by_hand()
    all_words = {word: [] for word in hand}
    for n, (best, near) in enumerate(pair for block in found for pair in zip(*block)):
        order = np.argsort(-near)
        floor = lambda m: NEAR if known[n] and known[m] else SURE if known[n] or known[m] else 9
        all_words[words[n]] = [words[m] for m, score in zip(best[order], near[order]) if m != n and score >= floor(m)]
    with open(out, "w") as file:
        for word in sorted(all_words):
            same = list(dict.fromkeys(hand.get(word, []) + all_words[word]))[:MOST]
            all_words[word] = same
            if same:
                file.write(f"{word} {' '.join(same)}\n")
    lines = sum(map(bool, all_words.values()))
    print(f"{lines} of {len(words)} words have others that mean the same")


if __name__ == "__main__":
    what, *rest = sys.argv[1:]
    part(int(rest[0]), int(rest[1]), rest[2]) if what == "part" else join(int(rest[0]), rest[1], rest[2])
