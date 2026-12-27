#!/usr/bin/env python3
"""Smoke test E2E Fase 2: portal wali/BK + catatan rahasia, notifikasi,
import CSV (pratinjau + sinkron NISN), pindah rombel, kenaikan kelas massal
dengan persetujuan Kepsek, backup, 2FA TOTP, ZIP massal, PWA manifest.
Pakai: python3 scripts/smoke_test_fase2.py [base_url]"""
import base64
import hashlib
import hmac as hmac_mod
import http.cookiejar
import re
import struct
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


def post_multipart(op, path, filename, content, ctype="text/csv"):
    boundary = "----UjiBatasFase2"
    body = (
        f"--{boundary}\r\n"
        f'Content-Disposition: form-data; name="file"; filename="{filename}"\r\n'
        f"Content-Type: {ctype}\r\n\r\n"
    ).encode() + content + f"\r\n--{boundary}--\r\n".encode()
    req = urllib.request.Request(BASE + path, data=body, method="POST")
    req.add_header("Content-Type", f"multipart/form-data; boundary={boundary}")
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

# --- Wali kelas: buat siswa di X PPLG 1, lalu wali mencatat ---
form = get(admin, "/siswa/baru")
opts = re.findall(r'<option value="([^"]+)">([^<]*X PPLG 1[^<]*)</option>', form)
check("pilihan rombel X PPLG 1 ditemukan", bool(opts))
rombel_x_pplg1 = opts[0][0] if opts else ""
nisn_wali = f"{int(time.time()) % 10000000000:010d}"
_, url = post(admin, "/siswa", {
    "nama": "ZZ WaliTest", "nisn": nisn_wali, "rombel_id": rombel_x_pplg1,
    "tahun_masuk": "2025", "jenis_kelamin": "P", "tanggal_masuk": "2025-07-14",
})
check("admin membuat siswa X PPLG 1", "/siswa/" in url, url)
wali_siswa_id = url.rstrip("/").split("/")[-1].split("?")[0]

wali = opener()
login(wali, "wali", "wali123")
ks = get(wali, "/kelas-saya")
check("portal Kelas Saya wali", "X PPLG 1" in ks and "ZZ WaliTest" in ks)

post(wali, f"/siswa/{wali_siswa_id}/catatan-wali", {
    "tanggal": "2025-09-01", "catatan": "Perkembangan belajar baik (uji fase2)",
})
d = get(wali, f"/siswa/{wali_siswa_id}")
check("catatan wali tersimpan", "Perkembangan belajar baik (uji fase2)" in d)

# --- BK: konseling rahasia hanya BK + Kepsek ---
bk = opener()
login(bk, "bk", "bk123")
bd = get(bk, "/bk")
check("dashboard BK termuat", "Dashboard Guru BK" in bd)
post(bk, f"/siswa/{wali_siswa_id}/catatan-bk", {
    "tanggal": "2025-09-02", "kategori": "Konseling",
    "catatan": "ISI-KONSELING-RAHASIA-XYZ",
})
d_tu = get(admin, f"/siswa/{wali_siswa_id}")
check("TU tidak melihat konseling BK", "ISI-KONSELING-RAHASIA-XYZ" not in d_tu)
kep = opener()
login(kep, "kepsek", "kepsek123")
d_kep = get(kep, f"/siswa/{wali_siswa_id}")
check("Kepala Sekolah melihat konseling BK", "ISI-KONSELING-RAHASIA-XYZ" in d_kep)
try:
    get(wali, "/bk")
    check("wali ditolak dari dashboard BK", False)
except urllib.error.HTTPError as e:
    check("wali ditolak dari dashboard BK", e.code == 403, f"HTTP {e.code}")

# --- Notifikasi ---
notif = get(admin, "/notifikasi")
check("notifikasi siswa baru diterima TU", "Siswa baru tercatat" in notif)
mbaca = re.search(r"/notifikasi/([0-9a-f-]{36})/baca", notif)
if mbaca:
    post(admin, f"/notifikasi/{mbaca.group(1)}/baca", {})
    check("tandai notifikasi dibaca", True)
else:
    check("tandai notifikasi dibaca", False, "form tidak ditemukan")

# --- Import CSV: pratinjau, simpan, lalu sinkron (update) ---
nisn_imp = f"{(int(time.time()) + 7) % 10000000000:010d}"
header = "nomor_induk,nis,nisn,nama,tempat_lahir,tanggal_lahir,jenis_kelamin,agama,alamat,telepon,email,rombel_nama,tanggal_masuk,tahun_masuk,asal_sekolah,jenjang_asal,ayah_nama,ibu_nama"
csv1 = (
    header + "\n"
    f",,{nisn_imp},ZZ ImportSatu,Kota,2010-02-02,L,Islam,Jl. Uji,081200000000,,X PPLG 1,2025-07-14,2025,SMP Uji,SMP/MTs,Ayah Imp,Ibu Imp\n"
    ",,123,ZZ RusakNISN,Kota,2010-02-02,L,Islam,Jl. Uji,0812,,X PPLG 1,2025-07-14,2025,SMP Uji,SMP/MTs,,\n"
).encode()
preview, _ = post_multipart(admin, "/import/pratinjau", "impor-uji.csv", csv1)
check("pratinjau import: 1 valid 1 gagal", "ZZ ImportSatu" in preview and "NISN harus 10 digit" in preview)
m = re.search(r"/import/([0-9a-f-]{36})/simpan", preview)
check("batch pratinjau dibuat", bool(m))
batch_id = m.group(1) if m else ""
_, url = post(admin, f"/import/{batch_id}/simpan", {})
check("import disimpan", "Import selesai" in urllib.parse.unquote_plus(url), url)
lst = get(admin, "/siswa?q=" + urllib.parse.quote("ZZ ImportSatu"))
check("siswa hasil import tampil", "ZZ ImportSatu" in lst)
imp_id = re.search(r'href="/siswa/([0-9a-f-]{36})"', lst).group(1)

# import ulang: harus beraksi Update, bukan duplikat
preview2, _ = post_multipart(admin, "/import/pratinjau", "impor-uji.csv", csv1)
check("import ulang terdeteksi Update", "Update (NISN sudah ada)" in preview2)
m2 = re.search(r"/import/([0-9a-f-]{36})/simpan", preview2)
post(admin, f"/import/{m2.group(1)}/simpan", {})
import json as _json
_api = _json.loads(get(admin, "/api/siswa?q=" + urllib.parse.quote("ZZ ImportSatu")))
check("tidak ada duplikat setelah sinkron", len(_api["data"]) == 1, f"jumlah={len(_api['data'])}")

# --- Pindah rombel manual ---
det = get(admin, f"/siswa/{imp_id}")
popts = re.findall(r'<option value="([^"]+)">([^<]*X TJKT 1[^<]*)</option>', det)
if popts:
    post(admin, f"/siswa/{imp_id}/pindah-rombel", {"rombel_id": popts[0][0]})
    det2 = get(admin, f"/siswa/{imp_id}")
    check("pindah rombel tercatat", "Pindah rombel oleh TU" in det2)
else:
    check("pindah rombel tercatat", False, "opsi rombel tujuan tidak ditemukan")

# --- Kenaikan kelas massal dengan persetujuan Kepsek ---
kv = get(admin, "/tahun-ajaran-baru")
check("halaman kenaikan kelas termuat", "Buat Tahun Ajaran Baru" in kv)
nama_ta_baru = f"UJI-{int(time.time())}"
_, url = post(admin, "/tahun-ajaran-baru/buat", {
    "nama": nama_ta_baru, "tanggal_mulai": "2026-07-13", "tanggal_selesai": "2027-06-30",
})
mt = re.search(r"ta=([0-9a-f-]{36})", url)
check("TA baru + salin rombel dibuat", bool(mt), url)
ta_baru = mt.group(1) if mt else ""
pratinjau = get(admin, f"/tahun-ajaran-baru?ta={ta_baru}")
check("pratinjau memuat ZZ WaliTest", "ZZ WaliTest" in pratinjau)
_, url = post(admin, "/tahun-ajaran-baru/ajukan", {
    "ta_target_id": ta_baru,
    f"status_{wali_siswa_id}": "Naik",
})
check("pengajuan kenaikan terkirim", "/persetujuan" in url, url)
pers = get(kep, "/persetujuan")
check("Kepsek melihat pengajuan kenaikan", "Kenaikan Kelas Massal" in pers)
ms = re.search(r"/persetujuan/([0-9a-f-]{36})/setujui", pers)
check("tombol setujui tersedia", bool(ms))
_, url = post(kep, f"/persetujuan/{ms.group(1)}/setujui", {})
check("kenaikan dieksekusi", "Kenaikan kelas selesai" in urllib.parse.unquote_plus(url), url)
det3 = get(admin, f"/siswa/{wali_siswa_id}")
check("siswa naik ke XI PPLG 1", "XI PPLG 1" in det3)

# --- Backup ---
_, url = post(admin, "/backup/buat", {})
check("backup dibuat", "Backup berhasil" in urllib.parse.unquote_plus(url), url)
bpage = get(admin, "/backup")
mb = re.search(r'href="(/backup/backup-[^"]+)"', bpage)
check("daftar cadangan tampil", bool(mb))
if mb:
    blob = get_bytes(admin, mb.group(1))
    check("unduh cadangan > 1KB", len(blob) > 1000, f"{len(blob)} byte")

# --- 2FA TOTP untuk pengguna baru ---
post(admin, "/pengguna", {
    "nama": "ZZ DuaFaktor", "username": "zz2fa", "password": "zz2fa123", "role": "guru_bk", "rombel_id": "",
})
u2 = opener()
login(u2, "zz2fa", "zz2fa123")
prof = get(u2, "/profil")
check("profil memuat undangan 2FA", "Mulai Aktivasi 2FA" in prof)
post(u2, "/profil/2fa/mulai", {})
prof = get(u2, "/profil")
msrc = re.search(r'mono-box">([A-Z2-7]{16,})<', prof)
check("rahasia 2FA diterbitkan", bool(msrc))
secret = msrc.group(1) if msrc else ""


def totp_code(secret_b32, at=None):
    key = base64.b32decode(secret_b32)
    counter = int(at or time.time()) // 30
    msg = struct.pack(">Q", counter)
    digest = hmac_mod.new(key, msg, hashlib.sha1).digest()
    off = digest[-1] & 0x0F
    code = (struct.unpack(">I", digest[off:off + 4])[0] & 0x7FFFFFFF) % 1000000
    return f"{code:06d}"


_, url = post(u2, "/profil/2fa/aktifkan", {"code": totp_code(secret)})
check("2FA diaktifkan", "berhasil diaktifkan" in urllib.parse.unquote_plus(url), url)
post(u2, "/logout", {})
u3 = opener()
post(u3, "/login", {"username": "zz2fa", "password": "zz2fa123"})
hal2fa = get(u3, "/login/2fa")
check("halaman kode 2FA termuat", "Verifikasi Dua Langkah" in hal2fa)
# Anti-replay: kode pada jendela yang sama dengan aktivasi akan ditolak;
# tunggu jendela 30 detik berikutnya agar kode login adalah kode baru.
time.sleep(30 - (int(time.time()) % 30) + 1)
_, url = post(u3, "/login/2fa", {"code": totp_code(secret)})
check("kode 2FA benar -> dashboard", url.rstrip("/").endswith("/dashboard"), url)

# --- ZIP massal & PWA ---
blob = get_bytes(admin, "/export/buku-induk-zip?tahun=2025")
check("ZIP cetak massal valid", blob[:2] == b"PK" and len(blob) > 1000, f"{len(blob)} byte")
man = get(admin, "/manifest.webmanifest")
check("manifest PWA", "Buku Induk" in man)

print(f"\nSelesai. Gagal: {check.failed}")
sys.exit(1 if check.failed else 0)
