#!/usr/bin/env python3
"""Smoke test E2E Fase 1: health, login, dashboard, list, detail,
buat siswa, cetak, API JSON, dan scoping RBAC wali kelas.
Pakai: python3 scripts/smoke_test.py [base_url]"""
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
    with op.open(url, timeout=15) as r:
        return r.read().decode("utf-8", "replace")


def post(op, path, data):
    body = urllib.parse.urlencode(data).encode()
    req = urllib.request.Request(BASE + path, data=body, method="POST")
    with op.open(req, timeout=15) as r:
        return r.read().decode("utf-8", "replace"), r.geturl()


def check(name, ok, extra=""):
    print(f"[{'PASS' if ok else 'FAIL'}] {name} {extra}")
    if not ok:
        check.failed += 1


check.failed = 0

# health (tunggu server siap)
op0 = opener()
for _ in range(20):
    try:
        h = get(op0, "/healthz")
        break
    except Exception:
        time.sleep(1)
else:
    print("Server tidak merespons")
    sys.exit(1)
check("healthz", '"ok"' in h)

# login admin
admin = opener()
get(admin, "/login")
_, url = post(admin, "/login", {"username": "admin", "password": "admin123"})
check("login admin -> dashboard", url.endswith("/dashboard"), url)

dash = get(admin, "/dashboard")
check("dashboard memuat statistik", "Siswa Aktif" in dash and "SMK" in dash)

lst = get(admin, "/siswa")
check("daftar siswa demo", "Andi Pratama" in lst and "Bunga Citra Lestari" in lst)
m = re.search(r'href="/siswa/([0-9a-f-]{36})"', lst)
check("tautan detail siswa ada", bool(m))
siswa_id = m.group(1) if m else ""

detail = get(admin, f"/siswa/{siswa_id}")
check("detail buku induk", "Biodata Siswa" in detail and "Riwayat Kelas" in detail and "Arsip Dokumen" in detail)

cetak = get(admin, f"/cetak/buku-induk/{siswa_id}")
check("cetak buku induk A4", "BUKU INDUK SISWA" in cetak and "Keterangan Orang Tua" in cetak)

api = get(admin, "/api/siswa?q=Andi")
check("API JSON pencarian", "Andi Pratama" in api and '"data"' in api)

# buat siswa baru melalui form
form = get(admin, "/siswa/baru")
rm = re.search(r'name="rombel_id".*?<option value="([^"]+)"', form, re.S)
check("form tambah siswa memuat rombel", bool(rm))
rombel_id = rm.group(1) if rm else ""
nisn_uji = f"{int(time.time()) % 10000000000:010d}"
_, url = post(admin, "/siswa", {
    "nama": "ZZ Siswa Uji", "nisn": nisn_uji, "rombel_id": rombel_id,
    "tahun_masuk": "2025", "jenis_kelamin": "L", "tanggal_masuk": "2025-07-14",
    "ayah_nama": "Ayah Uji", "ibu_nama": "Ibu Uji",
})
check("buat siswa -> detail", "/siswa/" in url and url != BASE + "/siswa/baru", url)
baru = get(admin, url)
check("siswa baru tampil di detail", "ZZ Siswa Uji" in baru and "Ayah Uji" in baru)

# mutasi keluar siswa uji -> terkunci
uid = url.rstrip("/").split("/")[-1].split("?")[0]
post(admin, f"/siswa/{uid}/mutasi", {
    "jenis": "Keluar", "tanggal": "2025-08-01",
    "sekolah_lawan": "SMK Lain", "alasan": "Pindah domisili", "nomor_surat": "470/1/2025",
})
locked = get(admin, f"/siswa/{uid}")
check("mutasi keluar mengunci arsip", "Mutasi Keluar" in locked and "terkunci sebagai arsip" in locked)

# RBAC: wali kelas hanya rombelnya (X PPLG 1) -> Andi (XII PPLG 1) tak terlihat
wali = opener()
post(wali, "/login", {"username": "wali", "password": "wali123"})
wlst = get(wali, "/siswa")
check("wali kelas ter-scope rombel", "Andi Pratama" not in wlst)

# RBAC: wali tidak boleh akses manajemen pengguna
try:
    get(wali, "/pengguna")
    check("wali ditolak dari /pengguna", False)
except urllib.error.HTTPError as e:
    check("wali ditolak dari /pengguna", e.code == 403, f"HTTP {e.code}")

# halaman master & audit untuk TU
mast = get(admin, "/master")
check("master data", "Tahun Ajaran" in mast and "Jurusan" in mast and "Rombel" in mast)
aud = get(admin, "/audit")
check("audit log mencatat aktivitas", "tambah_siswa" in aud or "login" in aud)

print(f"\nSelesai. Gagal: {check.failed}")
sys.exit(1 if check.failed else 0)
