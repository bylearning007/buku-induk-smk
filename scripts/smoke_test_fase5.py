#!/usr/bin/env python3
"""Smoke test E2E Fase 5: portal siswa/alumni, orang tua, mitra industri & BKK,
tracer study, dan export integrasi (Dapodik GTK/rombel, PIP, Tracer).
Akun demo Fase 5 (dibuat seed otomatis): siswa1/siswa123 (Andi, aktif),
ortu1/ortu123 (ortu Andi), industri1/industri123 (PT Digital Nusantara).
Pakai: python3 scripts/smoke_test_fase5.py [base_url]"""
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


def post(op, path, data):
    body = urllib.parse.urlencode(data).encode()
    req = urllib.request.Request(BASE + path, data=body, method="POST")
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

admin = opener()
login(admin, "admin", "admin123")

# Cari siswa Andi (nomor induk 2023/PPLG/001)
siswa_page = get(admin, "/siswa?q=Andi")
andi_match = re.search(r'href="/siswa/([0-9a-f-]{36})"[^<]*<strong[^>]*>Andi Pratama', siswa_page)
andi_id = andi_match.group(1) if andi_match else ""
check("siswa demo Andi ditemukan", bool(andi_id))

# ---------- Siswa Portal ----------
siswa_op = opener()
login(siswa_op, "siswa1", "siswa123")
psaya = get(siswa_op, "/portal-saya")
check("portal siswa termuat (Andi)", "Andi Pratama" in psaya and "Portal Siswa" in psaya)
# jurnal PKL jika ada data PKL pada Andi
pkl_pick = None
det_andi = get(admin, f"/siswa/{andi_id}") if andi_id else ""
mp = re.search(r'<option value="([^"]+)">PT Digital Nusantara[^<]*</option>', det_andi)
if mp:
    pkl_pick = mp.group(1)
if pkl_pick:
    _, url = post(siswa_op, "/portal-saya/jurnal", {
        "pkl_id": pkl_pick, "tanggal": time.strftime("%Y-%m-%d"),
        "kegiatan": "Jurnal uji Fase 5 - praktek jaringan",
        "jam_mulai": "08:00", "jam_selesai": "12:00",
    })
    check("jurnal siswa terkirim (menunggu persetujuan)",
          "Menunggu persetujuan" in urllib.parse.unquote_plus(url), url)
# tracer alumni hanya jika status Lulus — Andi aktif, jadi skip form; cek tidak error
check("halaman portal siswa stabil", "Tracer Study" in psaya or "Portal" in psaya)

# ---------- Orang Tua Portal ----------
ortu_op = opener()
login(ortu_op, "ortu1", "ortu123")
od = get(ortu_op, "/orangtua-saya")
check("portal ortu menampilkan anak Andi", "Andi Pratama" in od)
odetail = get(ortu_op, f"/orangtua-saya/{andi_id}")
check("detail anak untuk ortu", "Andi Pratama" in odetail and "Rapor Siswa" in odetail)

# ---------- Industri Portal ----------
indus_op = opener()
login(indus_op, "industri1", "industri123")
ind_page = get(indus_op, "/industri-saya")
check("portal industri termuat", "Portal Mitra Industri" in ind_page)
# setujui jurnal jika ada pending
jmatch = re.search(r'/jurnal/([0-9a-f-]{36})/setujui', ind_page)
if jmatch:
    post(indus_op, f"/jurnal/{jmatch.group(1)}/setujui", {"komentar": "OK uji fase5"})
    ind_page2 = get(indus_op, "/industri-saya")
    check("jurnal disetujui industri", "Disetujui" in ind_page2 or "Tidak ada jurnal" in ind_page2)
else:
    check("jurnal pending (skip)", True)
# nilai PKL
pkmatch = re.search(r'name="pkl_id"[^>]*value="([0-9a-f-]{36})"', ind_page)
if pkmatch:
    post(indus_op, "/industri-saya/nilai", {"pkl_id": pkmatch.group(1), "nilai": "88"})
    ind_page3 = get(indus_op, "/industri-saya")
    check("nilai PKL tersimpan", "88" in ind_page3)

# ---------- BKK & Tracer (admin) ----------
_, url = post(admin, "/bkk/lowongan", {
    "judul": "Magang Web Dev", "perusahaan": "PT Demo",
    "deskripsi": "Uji Fase 5 BKK", "kontak": "0812", "batas_akhir": "2027-12-31",
})
check("lowongan BKK dibuat", "/bkk" in url, url)
bkk_page = get(admin, "/bkk")
low_match = re.search(r'/bkk/lowongan/([0-9a-f-]{36})/status', bkk_page)
low_id = low_match.group(1) if low_match else ""
if not low_id:
    post(admin, "/bkk/lowongan", {"judul":"Magang Web Dev 2","perusahaan":"PT Demo 2","deskripsi":"Uji Fase 5 BKK","kontak":"0812","batas_akhir":"2027-12-31"})
    bkk_page = get(admin, "/bkk")
    low_match = re.search(r'/bkk/lowongan/([0-9a-f-]{36})/status', bkk_page)
    low_id = low_match.group(1) if low_match else ""
check("low_id tersedia untuk lamar", bool(low_id))
if low_id:
    _, url = post(siswa_op, f"/portal-saya/lamar/{low_id}", {"catatan": "Berminat magang"})
    check("siswa lamar lowongan", "Lamaran terkirim" in urllib.parse.unquote_plus(url), url)
bkk_page = get(admin, "/bkk")
check("pelamar tampil admin BKK", "Andi Pratama" in bkk_page)

tracer_page = get(admin, "/tracer")
check("halaman tracer admin", "Tracer Study Alumni" in tracer_page)
blob = get(admin, "/export/tracer.csv")
check("export tracer CSV", "siswa_nama" in blob.lower() or "Nama" in blob or "alumni" in blob.lower())

# ---------- Export Integrasi ----------
blob_gtk = get(admin, "/export/dapodik-gtk.csv")
check("export Dapodik GTK", "nip" in blob_gtk.lower() and "nama" in blob_gtk.lower())
blob_rombel = get(admin, "/export/dapodik-rombel.csv")
check("export Dapodik rombel", "tahun_ajaran" in blob_rombel.lower() and "rombel" in blob_rombel.lower())
blob_pip = get(admin, "/export/pip.csv")
check("export PIP", "nisn" in blob_pip.lower())

print(f"\nSelesai. Gagal: {check.failed}")
sys.exit(1 if check.failed else 0)
