#!/usr/bin/env python3
"""Smoke test E2E Fase 4: landing PPDB publik, buat gelombang+kuota,
pendaftaran online (+berkas, +token cek), duplikat NISN ditolak,
verifikasi->diterima->daftar ulang menjadi siswa buku induk,
tagihan massal SPP, pembayaran gateway + webhook bertanda tangan,
kuitansi, pembayaran manual dengan segregation of duties (bendahara),
dashboard & ekspor CSV keuangan.
Sebaiknya dijalankan pada database segar sebelum smoke lain.
Server uji harus diset PAYMENT_WEBHOOK_SECRET=testsecret.
Pakai: python3 scripts/smoke_test_fase4.py [base_url]"""
import hashlib
import hmac
import http.cookiejar
import json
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


def post_multipart(op, path, fields, files):
    boundary = "----UjiBatasFase4"
    chunks = []
    for k, v in fields.items():
        chunks.append(
            f'--{boundary}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode()
        )
    for (fname, filename, content, ctype) in files:
        chunks.append(
            (
                f'--{boundary}\r\nContent-Disposition: form-data; name="{fname}"; '
                f'filename="{filename}"\r\nContent-Type: {ctype}\r\n\r\n'
            ).encode()
            + content
            + b"\r\n"
        )
    chunks.append(f"--{boundary}--\r\n".encode())
    body = b"".join(chunks)
    req = urllib.request.Request(BASE + path, data=body, method="POST")
    req.add_header("Content-Type", f"multipart/form-data; boundary={boundary}")
    with op.open(req, timeout=20) as r:
        return r.read().decode("utf-8", "replace"), r.geturl()


def login(op, username, password):
    post(op, "/login", {"username": username, "password": password})


def option_value(html, label_contains):
    m = re.search(r'<option value="([^"]+)">[^<]*' + re.escape(label_contains) + r"[^<]*</option>", html)
    return m.group(1) if m else ""


def check(name, ok, extra=""):
    print(f"[{'PASS' if ok else 'FAIL'}] {name} {extra}")
    if not ok:
        check.failed += 1


check.failed = 0

# Landing publik tanpa login
pub = opener()
landing = get(pub, "/ppdb")
check("landing PPDB publik", "SMK Nusantara" in landing and "Penerimaan Peserta Didik Baru" in landing)

admin = opener()
login(admin, "admin", "admin123")

# Tahun ajaran tujuan + gelombang + kuota + rombel tujuan
post(admin, "/master/tahun-ajaran", {
    "nama": "2026/2027", "tanggal_mulai": "2026-07-13", "tanggal_selesai": "2027-06-30",
})
adm = get(admin, "/ppdb-admin")
ta2026 = option_value(adm, "2026/2027")
jur_pplg = option_value(adm, "PPLG -")
check("opsi TA 2026/2027 & jurusan PPLG", bool(ta2026 and jur_pplg))
_, url = post(admin, "/ppdb-admin/gelombang", {
    "nama": "PPDB 2026/2027 Gelombang 1", "tahun_ajaran_id": ta2026,
    "tanggal_mulai": "2026-01-05", "tanggal_selesai": "2026-04-30",
})
mg = re.search(r"gelombang=([0-9a-f-]{36})", url)
check("gelombang dibuat", bool(mg), url)
gid = mg.group(1) if mg else ""
post(admin, "/ppdb-admin/kuota", {
    "gelombang_id": gid, "jurusan_id": jur_pplg, "jalur": "Reguler", "kuota": "2",
})
master = get(admin, "/master")
ta2026_m = option_value(master, "2026/2027")
jur_pplg_m = option_value(master, "PPLG -")
post(admin, "/master/rombel", {
    "tahun_ajaran_id": ta2026_m, "jurusan_id": jur_pplg_m, "nama": "X PPLG 9",
    "tingkat": "10", "wali_nama": "Sri Wahyuni, S.Pd.", "ruang": "Lab 9",
})

# Pendaftaran publik dengan berkas
nisn = f"{int(time.time()) % 10000000000:010d}"
fields = {
    "gelombang_id": gid, "jalur": "Reguler", "jurusan_id": jur_pplg,
    "nama": "ZZ CalonSiswa", "nisn": nisn, "nik": "3201010101010001",
    "tempat_lahir": "Nusantara", "tanggal_lahir": "2010-03-04",
    "jenis_kelamin": "L", "agama": "Islam", "alamat": "Jl. Uji No. 9",
    "telepon": "081200000000", "email": "", "asal_sekolah": "SMP Uji",
    "nama_ayah": "Ayah Calon", "nama_ibu": "Ibu Calon",
}
files = [("file", "akta.pdf", b"%PDF-1.4 berkas uji akta", "application/pdf")]
_, url = post_multipart(pub, "/ppdb/daftar", fields, files)
q = urllib.parse.parse_qs(urllib.parse.urlparse(url).query)
no_daftar = q.get("no", [""])[0]
token = q.get("token", [""])[0]
check("pendaftaran online -> cek status", bool(no_daftar and token), url)
cek = get(pub, f"/ppdb/cek?no={no_daftar}&token={token}")
check("status awal Menunggu Verifikasi", "Menunggu Verifikasi" in cek and "ZZ CalonSiswa" in cek)

# Duplikat NISN ditolak
body, _ = post_multipart(pub, "/ppdb/daftar", fields, [])
check("NISN duplikat ditolak", "sudah terdaftar" in body)

# Admin: detail + berkas
lst = get(admin, f"/ppdb-admin?gelombang={gid}")
check("pendaftar tampil di admin", "ZZ CalonSiswa" in lst)
mp = re.search(r'href="/ppdb/([0-9a-f-]{36})"', lst)
check("tautan detail pendaftar", bool(mp))
pid = mp.group(1) if mp else ""
det = get(admin, f"/ppdb/{pid}")
check("detail + berkas akta.pdf", "akta.pdf" in det)
mb = re.search(r'href="(/ppdb/berkas/[0-9a-f-]{36}/file)"', det)
blob = get_bytes(admin, mb.group(1)) if mb else b""
check("unduh berkas pendaftaran", blob.startswith(b"%PDF"), f"{len(blob)} byte")

post(admin, f"/ppdb/{pid}/verifikasi", {})
det = get(admin, f"/ppdb/{pid}")
check("berkas terverifikasi", "Terverifikasi" in det)
post(admin, f"/ppdb/{pid}/terima", {"nilai_seleksi": "85"})
det = get(admin, f"/ppdb/{pid}")
check("dinyatakan diterima (nilai 85)", "Diterima" in det and "85" in det)

_, url = post(admin, f"/ppdb/{pid}/daftar-ulang", {})
check("daftar ulang -> buku induk", "/siswa/" in url, url)
body = get(admin, url)
check("buku induk siswa baru", "ZZ CalonSiswa" in body and "/PPLG/" in body)
siswa_id = url.rstrip("/").split("/")[-1].split("?")[0]
cek2 = get(pub, f"/ppdb/cek?no={no_daftar}&token={token}")
check("cek publik: Daftar Ulang", "Daftar Ulang" in cek2)

# Keuangan: jenis bawaan + tagihan massal SPP
jen = get(admin, "/keuangan/jenis")
check("jenis tagihan bawaan SPP", "SPP Bulanan" in jen)
tag_page = get(admin, "/keuangan/tagihan")
spp_id = option_value(tag_page, "SPP Bulanan")
check("opsi SPP pada form tagihan", bool(spp_id))
_, url = post(admin, "/keuangan/tagihan/massal", {
    "jenis_tagihan_id": spp_id, "periode": "2026-07",
    "jatuh_tempo": "2026-07-10", "jurusan_id": "", "tingkat": "",
})
check("tagihan massal terbit", "tagihan dibuat" in urllib.parse.unquote_plus(url), url)

tpage = get(admin, "/keuangan/tagihan?q=" + urllib.parse.quote("ZZ CalonSiswa"))
check("tagihan siswa baru tampil", "ZZ CalonSiswa" in tpage)
name_idx = tpage.find("<strong>ZZ CalonSiswa</strong>")
idx = tpage.find("2026-07</td>", name_idx) if name_idx >= 0 else -1
mgw = re.search(r"/keuangan/tagihan/([0-9a-f-]{36})/bayar-gateway", tpage[idx:]) if idx >= 0 else None
check("aksi gateway ditemukan", bool(mgw))
tid = mgw.group(1) if mgw else ""
_, url = post(admin, f"/keuangan/tagihan/{tid}/bayar-gateway", {"metode": "QRIS"})
mref = re.search(r"(GW\d{6}-[0-9A-Fa-f]+)", urllib.parse.unquote_plus(url))
check("transaksi gateway dibuat (ref)", bool(mref), url)
ref = mref.group(1) if mref else ""

# Webhook bertanda tangan
payload = json.dumps({"gateway_ref": ref, "status": "paid"}).encode()
sig = hmac.new(b"testsecret", payload, hashlib.sha256).hexdigest()
req = urllib.request.Request(
    BASE + "/webhook/pembayaran/xendit", data=payload, method="POST"
)
req.add_header("Content-Type", "application/json")
req.add_header("X-Signature", sig)
with urllib.request.urlopen(req, timeout=20) as r:
    wbody = r.read().decode()
check("webhook gateway diterima", '"ok":true' in wbody.replace(" ", ""), wbody.strip()[:60])

tpage2 = get(admin, "/keuangan/tagihan?q=" + urllib.parse.quote("ZZ CalonSiswa"))
name_idx2 = tpage2.find("<strong>ZZ CalonSiswa</strong>")
idx2 = tpage2.find("2026-07</td>", name_idx2) if name_idx2 >= 0 else -1
seg = tpage2[idx2:idx2 + 900] if idx2 >= 0 else ""
check("tagihan SPP lunas via gateway", "badge-green" in seg and "Lunas" in seg)

pay_page = get(admin, "/keuangan/pembayaran")
mk = re.search(r"/keuangan/kuitansi/([0-9a-f-]{36})", pay_page)
check("kuitansi tersedia", bool(mk))
if mk:
    kw = get(admin, f"/keuangan/kuitansi/{mk.group(1)}")
    check("isi kuitansi", "KUITANSI" in kw and ref in kw)

# Pembayaran manual + segregation of duties
post(admin, "/keuangan/tagihan/baru", {
    "siswa_id": siswa_id, "jenis_tagihan_id": spp_id,
    "periode": "2026-08", "jatuh_tempo": "",
})
tpage3 = get(admin, "/keuangan/tagihan?q=" + urllib.parse.quote("ZZ CalonSiswa"))
name_idx3 = tpage3.find("<strong>ZZ CalonSiswa</strong>")
idx3 = tpage3.find("2026-08</td>", name_idx3) if name_idx3 >= 0 else -1
mb2 = re.search(r"/keuangan/tagihan/([0-9a-f-]{36})/bayar\"", tpage3[idx3:]) if idx3 >= 0 else None
check("tagihan manual baru ditemukan", bool(mb2))
tid2 = mb2.group(1) if mb2 else ""
post(admin, f"/keuangan/tagihan/{tid2}/bayar", {
    "jumlah": "150000", "metode": "Tunai", "bukti_nomor": "TRX-UJI-1",
    "dibayar_oleh": "Orang Tua Uji", "keterangan": "",
})
ppage = get(admin, "/keuangan/pembayaran")
check("pembayaran manual tercatat", "TRX-UJI-1" in ppage)

post(admin, "/pengguna", {
    "nama": "Bendahara Uji", "username": "bendahara1", "password": "bendahara123",
    "role": "bendahara", "rombel_id": "",
})
bend = opener()
login(bend, "bendahara1", "bendahara123")
ppage_b = get(bend, "/keuangan/pembayaran")
idx_trx = ppage_b.find("TRX-UJI-1")
mv = re.search(r"/keuangan/pembayaran/([0-9a-f-]{36})/verifikasi", ppage_b[idx_trx:]) if idx_trx >= 0 else None
check("bendahara melihat tombol verifikasi", bool(mv))
pay_id = mv.group(1) if mv else ""
_, url = post(admin, f"/keuangan/pembayaran/{pay_id}/verifikasi", {})
check("pencatat tidak bisa verifikasi sendiri", "Tidak dapat memverifikasi" in urllib.parse.unquote_plus(url))
_, url = post(bend, f"/keuangan/pembayaran/{pay_id}/verifikasi", {})
check("bendahara memverifikasi", "terverifikasi" in urllib.parse.unquote_plus(url).lower(), url)
tpage4 = get(admin, "/keuangan/tagihan?q=" + urllib.parse.quote("ZZ CalonSiswa"))
check("dua tagihan lunas (badge hijau >=2)", tpage4.count("badge-green") >= 2,
      f"badge-green={tpage4.count('badge-green')}")

dash = get(admin, "/keuangan")
check("dashboard keuangan termuat", "Keuangan Sekolah" in dash)
exp = get_bytes(admin, "/export/keuangan.csv").decode("utf-8", "replace")
check("ekspor CSV keuangan", "ZZ CalonSiswa" in exp)

print(f"\nSelesai. Gagal: {check.failed}")
sys.exit(1 if check.failed else 0)
