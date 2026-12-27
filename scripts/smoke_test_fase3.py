#!/usr/bin/env python3
"""Smoke test E2E Fase 3: GTK guru + penugasan, kurikulum seed, jadwal +
konflik, absensi harian, portal mengajar, input nilai sesuai penugasan
(termasuk penolakan mapel tak ditugaskan), kunci rapor + snapshot,
perubahan nilai terkunci oleh TU dengan alasan, transkrip, ekspor e-Rapor,
industri PKL (peringatan MoU), jurnal PKL, SK mengajar.
Sebaiknya dijalankan pada database segar sebelum smoke Fase 1/2.
Pakai: python3 scripts/smoke_test_fase3.py [base_url]"""
import http.cookiejar
import re
import sys
import time
import urllib.parse
import urllib.request

BASE = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:18080"


def opener():
    cj = http.cookiejar.CookieJar()
    return urllib.request.build_opener(urllib.request.HTTPCookieProcessor(cj))


def get(op, path):
    url = path if path.startswith("http") else BASE + path
    with op.open(url, timeout=20) as r:
        return r.read().decode("utf-8", "replace")


def get_bytes(op, path):
    url = path if path.startswith("http") else BASE + path
    with op.open(url, timeout=20) as r:
        return r.read()


def post(op, path, data):
    body = urllib.parse.urlencode(data).encode()
    req = urllib.request.Request(BASE + path, data=body, method="POST")
    with op.open(req, timeout=20) as r:
        return r.read().decode("utf-8", "replace"), r.geturl()


def login(op, username, password):
    post(op, "/login", {"username": username, "password": password})


def check(name, ok, extra=""):
    print(f"[{'PASS' if ok else 'FAIL'}] {name} {extra}")
    if not ok:
        check.failed += 1


check.failed = 0

admin = opener()
login(admin, "admin", "admin123")

# Kurikulum bawaan terisi otomatis
kur = get(admin, "/kurikulum")
check("kurikulum bawaan (seed mapel)", "Matematika" in kur and "Pemrograman Web" in kur)

# Buat akun guru lalu tautkan ke data GTK
post(admin, "/pengguna", {
    "nama": "ZZ GuruMapel", "username": "zz3guru", "password": "zz3guru123",
    "role": "guru", "rombel_id": "",
})
glist = get(admin, "/guru")
mu = re.search(r'<option value="([^"]+)">ZZ GuruMapel \(zz3guru\)</option>', glist)
check("opsi tautan akun guru ditemukan", bool(mu))
user_guru_id = mu.group(1) if mu else ""
_, url = post(admin, "/guru", {
    "nama": "ZZ GuruMapel", "user_id": user_guru_id,
    "nip": "19800101 200501 1 001", "nuptk": "1234567890123456",
    "jenis_kelamin": "P", "status_kepegawaian": "PNS",
    "bidang_keahlian": "Matematika", "aktif": "1",
})
check("data guru dibuat", "/guru/" in url, url)
guru_id = url.rstrip("/").split("/")[-1].split("?")[0]

gdet = get(admin, f"/guru/{guru_id}")


def option_value(html, label_contains):
    m = re.search(r'<option value="([^"]+)">[^<]*' + re.escape(label_contains) + r"[^<]*</option>", html)
    return m.group(1) if m else ""


ta_id = option_value(gdet, "2025/2026")
matematika_id = option_value(gdet, "Matematika")
rombel_x1 = option_value(gdet, "X PPLG 1")
check("opsi TA/mapel/rombel ter-parse", bool(ta_id and matematika_id and rombel_x1),
      f"ta={ta_id[:8]} mat={matematika_id[:8]} rombel={rombel_x1[:8]}")

_, url = post(admin, f"/guru/{guru_id}/penugasan", {
    "tahun_ajaran_id": ta_id, "semester": "Ganjil", "mapel_id": matematika_id,
    "rombel_id": rombel_x1, "jp_per_minggu": "4", "sk_nomor": "SK-UJI-1",
})
gdet = get(admin, f"/guru/{guru_id}")
check("penugasan tercatat + beban 4 JP", "SK-UJI-1" in gdet and "4 JP" in gdet)

# Siswa uji di X PPLG 1
form = get(admin, "/siswa/baru")
rombel_id = option_value(form, "X PPLG 1")
nisn = f"{int(time.time()) % 10000000000:010d}"
_, url = post(admin, "/siswa", {
    "nama": "ZZ Fase3", "nisn": nisn, "rombel_id": rombel_id,
    "tahun_masuk": "2025", "jenis_kelamin": "L", "tanggal_masuk": "2025-07-14",
})
check("siswa uji dibuat di X PPLG 1", "/siswa/" in url, url)
siswa_id = url.rstrip("/").split("/")[-1].split("?")[0]

# Jadwal + deteksi konflik
weekday = time.localtime().tm_wday  # Mon=0..Sun=6
hari_ini = weekday + 1 if weekday < 6 else 1
_, url = post(admin, "/jadwal", {
    "semester": "Ganjil", "rombel_id": rombel_x1, "hari": str(hari_ini),
    "jp_mulai": "1", "jp_selesai": "2", "mapel_id": matematika_id,
    "guru_id": guru_id, "ruang": "Ruang Uji",
})
check("jadwal dibuat", "Jadwal ditambahkan" in urllib.parse.unquote_plus(url), url)
_, url = post(admin, "/jadwal", {
    "semester": "Ganjil", "rombel_id": rombel_x1, "hari": str(hari_ini),
    "jp_mulai": "2", "jp_selesai": "3", "mapel_id": matematika_id,
    "guru_id": guru_id, "ruang": "Ruang Uji",
})
check("konflik jadwal ditolak", "Konflik" in urllib.parse.unquote_plus(url), url)

# Absensi harian (Sakit) oleh TU
today = time.strftime("%Y-%m-%d")
post(admin, "/absensi/simpan", {
    "tanggal": today, "rombel_id": rombel_x1, f"status_{siswa_id}": "Sakit",
})
abs_page = get(admin, f"/absensi?tanggal={today}&rombel_id={rombel_x1}")
check("absensi Sakit tersimpan", 'value="Sakit" selected' in abs_page and "ZZ Fase3" in abs_page)

# Portal mengajar guru
guru_op = opener()
login(guru_op, "zz3guru", "zz3guru123")
meng = get(guru_op, "/mengajar")
check("portal mengajar guru", "ZZ GuruMapel" in meng and "Penugasan Mengajar" in meng)
if weekday < 6:
    check("jadwal hari ini tampil di portal guru", "Matematika" in meng)

# Nilai oleh guru pengampu (sesuai penugasan)
_, url = post(guru_op, f"/siswa/{siswa_id}/nilai", {
    "tahun_ajaran_id": ta_id, "semester": "Ganjil", "mapel_id": matematika_id,
    "guru_id": "", "komponen": "Sumatif", "nilai": "87.5", "predikat": "",
    "deskripsi": "Bagus", "alasan": "",
})
det = get(guru_op, f"/siswa/{siswa_id}")
check("nilai guru tersimpan (87.5/B)", "87.5" in det and "Bagus" in det)

# Guru mencoba mapel yang tidak ditugaskan -> ditolak
adm_det = get(admin, f"/siswa/{siswa_id}")
bindo_id = option_value(adm_det, "Bahasa Indonesia")
_, url = post(guru_op, f"/siswa/{siswa_id}/nilai", {
    "tahun_ajaran_id": ta_id, "semester": "Ganjil", "mapel_id": bindo_id,
    "guru_id": "", "komponen": "Sumatif", "nilai": "90", "predikat": "",
    "deskripsi": "", "alasan": "",
})
check("nilai mapel tak ditugaskan ditolak", "tidak ditugaskan" in urllib.parse.unquote_plus(url), url)

# Kunci & terbitkan rapor rombel
_, url = post(admin, "/rapor/kunci", {
    "rombel_id": rombel_x1, "ta_id": ta_id, "semester": "Ganjil",
})
check("rapor dikunci & terbit", "berhasil terbit" in urllib.parse.unquote_plus(url), url)
rap = get(admin, f"/rapor/{siswa_id}?ta={ta_id}&semester=Ganjil")
check("cetak rapor final (bukan draft)", "LAPORAN HASIL BELAJAR" in rap and "87.5" in rap and "DRAFT" not in rap)

# Guru tidak bisa mengubah nilai terkunci; TU bisa dengan alasan
mn = re.search(r"/nilai/([0-9a-f-]{36})/ubah", rap)
det_now = get(admin, f"/siswa/{siswa_id}")
mn = re.search(r"/nilai/([0-9a-f-]{36})/ubah", det_now)
check("id nilai ditemukan untuk uji kunci", bool(mn))
nilai_id = mn.group(1) if mn else ""
_, url = post(guru_op, f"/nilai/{nilai_id}/ubah", {
    "nilai": "95", "predikat": "", "deskripsi": "", "alasan": "",
})
check("guru ditolak mengubah nilai terkunci", "terkunci" in urllib.parse.unquote_plus(url), url)
post(admin, f"/nilai/{nilai_id}/ubah", {
    "nilai": "91", "predikat": "", "deskripsi": "Koreksi TU", "alasan": "Koreksi input awal",
})
det2 = get(admin, f"/siswa/{siswa_id}")
check("TU mengubah nilai terkunci dengan alasan (91)", ">91<" in det2 or "91" in det2)

# Transkrip + ekspor e-Rapor
trs = get(admin, f"/transkrip/{siswa_id}")
check("transkrip termuat", "TRANSKRIP NILAI" in trs and "Matematika" in trs)
blob = get_bytes(admin, f"/export/erapor.csv?ta={ta_id}&semester=Ganjil").decode("utf-8", "replace")
check("ekspor e-Rapor CSV", "ZZ Fase3" in blob and "matematika" in blob.lower())

# Mitra industri + peringatan MoU lewat
post(admin, "/industri", {
    "nama": "PT Uji Nusantara", "alamat": "Kawasan Industri", "kontak": "081200000000",
    "penanggung_jawab": "HRD PT Uji", "mou_nomor": "MoU-01/2026",
    "mou_mulai": "2024-01-01", "mou_selesai": "2020-01-01",
})
ind = get(admin, "/industri")
check("industri + peringatan MoU", "PT Uji Nusantara" in ind and "berakhir" in ind)

# PKL + jurnal + persetujuan guru
_, url = post(admin, f"/siswa/{siswa_id}/pkl", {
    "industri_id": "", "industri": "PT Uji Nusantara", "alamat_industri": "",
    "pembimbing_industri": "Budi HRD", "guru_pembimbing": "ZZ GuruMapel",
    "mulai": "2025-07-01", "selesai": "2025-09-30", "nilai": "", "keterangan": "",
})
det3 = get(admin, f"/siswa/{siswa_id}")
mp = re.search(r'<option value="([^"]+)">PT Uji Nusantara', det3)
pkl_id = mp.group(1) if mp else ""
check("PKL siswa uji dibuat", bool(pkl_id))
post(admin, f"/siswa/{siswa_id}/jurnal", {
    "pkl_id": pkl_id, "tanggal": today,
    "kegiatan": "Merakit jaringan dasar (uji fase3)",
    "jam_mulai": "08:00", "jam_selesai": "12:00",
})
det4 = get(admin, f"/siswa/{siswa_id}")
check("jurnal PKL menunggu persetujuan", "Merakit jaringan dasar (uji fase3)" in det4 and "Menunggu" in det4)
mj = re.search(r"/jurnal/([0-9a-f-]{36})/setujui", det4)
check("form setujui jurnal ada", bool(mj))
if mj:
    post(admin, f"/jurnal/{mj.group(1)}/setujui", {"komentar": "Bagus, lanjutkan"})
    det5 = get(admin, f"/siswa/{siswa_id}")
    check("jurnal disetujui pembimbing", "Disetujui" in det5)

# SK pembagian tugas
sk = get(admin, f"/guru/sk?ta={ta_id}&semester=Ganjil")
check("SK mengajar tercetak", "SURAT KEPUTUSAN" in sk and "ZZ GuruMapel" in sk)

print(f"\nSelesai. Gagal: {check.failed}")
sys.exit(1 if check.failed else 0)
