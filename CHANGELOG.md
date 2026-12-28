# Changelog

## v0.2.0 - 2026-12-28
- Fitur lanjutkan/update clone: manifest `_octopus-manifest.tsv` mencatat
  ETag/Last-Modified tiap file; clone ulang ke folder yang sama memakai
  ulang file yang tidak berubah dan hanya mengunduh yang baru/berubah.
  Clone terputus bisa dilanjutkan. Centang GUI aktif secara bawaan,
  opsi CMD `--no-update` untuk mematikannya.
- Folder hasil bawaan kini mengarah ke Desktop OneDrive bila ada.
- Laporan clone menambah baris "Dipakai ulang (tidak berubah)".

## v0.1.3 - 2026-12-28
- Build Windows MSVC dengan CRT statis (satu .exe, tanpa DLL tambahan),
  ikon gurita dan info produk tertanam di .exe.

## v0.1.0 - 2026-12-28
- Rilis pertama: GUI desktop ungu plastik bening + logo gurita, mode CMD,
  crawl satu host, unduh aset termasuk CDN, tulis ulang link untuk
  dibuka offline, hormati robots.txt.
