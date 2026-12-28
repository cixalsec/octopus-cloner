```
╔═══════════════════════════════════════════════════════════╗
║                                                           ║
║    ██████╗  ██████╗████████╗ ██████╗ ██████╗ ██╗   ██╗   ║
║   ██╔═══██╗██╔════╝╚══██╔══╝██╔═══██╗██╔══██╗██║   ██║   ║
║   ██║   ██║██║        ██║   ██║   ██║██████╔╝██║   ██║   ║
║   ██║   ██║██║        ██║   ██║   ██║██╔═══╝ ██║   ██║   ║
║   ╚██████╔╝╚██████╗   ██║   ╚██████╔╝██║     ╚██████╔╝   ║
║    ╚═════╝  ╚═════╝   ╚═╝    ╚═════╝ ╚═╝      ╚═════╝    ║
║                                                           ║
║         OCTOPUS CLONER  v0.2.0                            ║
╚═══════════════════════════════════════════════════════════╝
```

# 🐙 OCTOPUS CLONER

**Clone website lengkap untuk dibuka offline — cepat, ringan, satu file .exe**

![Rust](https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white)
![Windows](https://img.shields.io/badge/Windows-0078D6?style=for-the-badge&logo=windows&logoColor=white)
![License](https://img.shields.io/badge/License-MIT-yellow?style=for-the-badge)
![Version](https://img.shields.io/badge/Version-0.2.0-red?style=for-the-badge)

> *Website cloner aplikasi desktop berbasis Rust, dibuat dari nol dengan fungsi sejenis WinHTTrack/HTTrack: mengunduh website beserta halaman dan asetnya, lalu menulis ulang link menjadi relatif supaya hasilnya bisa dibuka offline tanpa internet.*

![Tampilan OCTOPUS CLONER](assets/screenshot-gui.png)

---

## ✨ Fitur Unggulan

### 🖥️ GUI Ungu Plastik Bening
Tampilan desktop ungu glossy efek plastik bening dengan logo gurita — satu file `.exe`, tanpa installer, tanpa DLL tambahan. Tinggal klik dua kali, langsung jalan.

### 🕸️ Crawl Satu Host Mendalam
Mengikuti link halaman di dalam satu host dengan batas kedalaman yang bisa diatur (default 3 lapis), batas jumlah file, dan jeda antar request supaya tidak membebani server tujuan.

### 🎨 Aset Lengkap Termasuk CDN
Mengunduh CSS, JS, gambar, font, dan video — termasuk aset dari host lain seperti CDN gambar/font bila opsi diaktifkan.

### 🔗 Link Ditulis Ulang untuk Offline
Semua link di HTML, CSS, dan JS diubah menjadi path relatif lokal, termasuk `srcset`, `url(...)` di CSS, dan chunk JS relatif. Hasil clone dibuka dari folder lokal dan tampil utuh tanpa internet.

### 🔄 Lanjutkan / Update Clone
Clone ulang ke folder hasil yang sama hanya mengunduh file yang baru atau berubah (memakai ETag/Last-Modified server). Clone yang terputus di tengah jalan bisa dilanjutkan tanpa mengulang dari nol. Catatannya tersimpan di `_octopus-manifest.tsv` di folder hasil.

### 🛡️ Menghormati robots.txt
Secara default mengikuti aturan `robots.txt` website tujuan. Bisa dimatikan khusus untuk website milikmu sendiri.

### ⌨️ Mode CMD Juga Tersedia
File `.exe` yang sama bisa dijalankan dari Command Prompt untuk otomasi dan scripting.

### 📋 Log Langsung & Laporan
Proses clone terpantau real-time di jendela aplikasi, ada tombol Berhenti, dan laporan `_octopus-report.txt` tersimpan di folder hasil.

---

## 🖥️ Persyaratan Sistem

| Komponen | Requirement |
| --- | --- |
| 💻 Sistem Operasi | Windows 10 / 11 (64-bit) |
| 📡 Internet | Koneksi stabil untuk mengunduh website tujuan |
| 💾 Storage | Sesuai ukuran website yang di-clone |
| 📦 Dependensi | Tidak ada — satu file `.exe` mandiri |

---

## 📦 Instalasi

**Cara termudah — unduh versi siap pakai:**

1. Buka halaman [**Releases**](../../releases) repo ini
2. Unduh `OCTOPUS-CLONER-v0.2.0-windows.zip`
3. Ekstrak, lalu jalankan `OCTOPUS-CLONER.exe`

> 💡 **Catatan:** karena belum ditandatangani sertifikat resmi, Windows SmartScreen mungkin muncul saat pertama kali dijalankan. Klik **More info → Run anyway**.

**Build dari source** (butuh [Rust](https://rustup.rs)):

```bash
git clone https://github.com/cixalsec/octopus-cloner.git
cd octopus-cloner
cargo build --release
```

Hasilnya di `target/release/octopus-cloner` (`.exe` di Windows).
Build hanya mesin + CMD tanpa GUI: `cargo build --release --no-default-features`.

---

## 🚀 Cara Penggunaan

**Lewat GUI:**

```
┌──────────────────────────────────────────────────┐
│  [1] Masukkan URL website                        │
│      contoh: https://example.com                 │
│                                                  │
│  [2] Pilih folder hasil                          │
│      default: Desktop/OctopusCloner              │
│                                                  │
│  [3] Atur kedalaman link, maks file, jeda        │
│      rekomendasi: kedalaman 3, jeda 200 ms       │
│                                                  │
│  [4] Tekan MULAI CLONE, tunggu selesai,          │
│      lalu tekan Buka Hasil Clone                 │
└──────────────────────────────────────────────────┘
```

**Lewat CMD:**

```bash
OCTOPUS-CLONER.exe https://example.com -o hasil --depth 2 --max-files 500 --delay 200
```

Opsi: `-o/--output`, `--depth`, `--max-files`, `--delay` (ms), `--no-robots`, `--no-external`, `--no-update` (matikan lanjutkan/update), `--help`.

---

## 📁 Struktur Output

Struktur folder hasil mengikuti host + path aslinya, mirip HTTrack:

```
📂 OctopusCloner/
├── 📂 nama-host/
│   ├── index.html          → halaman awal
│   ├── tentang.html        → halaman lain
│   └── 📂 assets/          → CSS, JS, gambar, font
├── 📂 cdn-host-lain/       → aset dari CDN (bila diaktifkan)
├── _octopus-report.txt     → laporan hasil clone
└── _octopus-manifest.tsv   → catatan untuk lanjutkan/update
```

Buka `nama-host/index.html` di browser — website tampil offline, lengkap dengan gambar dan styling-nya.

---

## ⚠️ Catatan Penting

> **Harap baca sebelum menggunakan:**

- ✅ **Gunakan untuk website milikmu sendiri**, untuk backup, belajar struktur website, atau website yang kamu punya izin untuk menyalinnya
- 🤖 **robots.txt dihormati secara default** — matikan hanya untuk website sendiri
- ⏱️ **Jeda antar request** jangan dibuat 0 untuk website orang lain, supaya server tujuan tidak terbebani
- 🔐 Halaman di balik login tidak bisa di-clone (tidak ada cookie sesi)
- ⚙️ Website yang isinya dirender penuh oleh JavaScript (SPA) hanya terunduh kerangka + file JS-nya; data dari API saat runtime tidak ikut tersimpan — batasan yang sama seperti HTTrack
- 📝 Form, pencarian, dan fitur server-side tidak berfungsi offline
- 🔗 Link ke website lain tidak diikuti (hanya asetnya yang diunduh)

---

## 🛠️ Tech Stack

![Rust](https://img.shields.io/badge/-Rust-000000?style=for-the-badge&logo=rust&logoColor=white)
![egui](https://img.shields.io/badge/-egui%20%2F%20eframe-7B2CBF?style=for-the-badge)
![ureq](https://img.shields.io/badge/-ureq%20HTTP-009688?style=for-the-badge)
![scraper](https://img.shields.io/badge/-scraper-FF6F00?style=for-the-badge)

---

## 👤 Author

```
╔════════════════════════════════╗
║   Crafted with ❤️  by CIXAL   ║
║          Version 0.2.0         ║
╚════════════════════════════════╝
```

![GitHub](https://img.shields.io/badge/GitHub-CIXAL-181717?style=for-the-badge&logo=github&logoColor=white)

*"Automate the boring stuff, focus on what matters."*

---

⭐ Jika tool ini membantu, jangan lupa kasih **star** di repo ini! ⭐

**Lisensi:** MIT. Kode ditulis dari nol; tidak memakai kode, aset, atau merek WinHTTrack/HTTrack.
