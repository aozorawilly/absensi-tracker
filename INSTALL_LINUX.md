# Instalasi Absensi Tracker di Linux (Semua Distro)

## 1. Pilih paket
- Universal: AppImage (disarankan)
- Ubuntu/Debian: .deb
- Fedora/RHEL: .rpm
- Arch: .pkg.tar.zst atau build dari PKGBUILD

## 2. Dependency sistem

### Ubuntu / Debian
```bash
sudo apt update
sudo apt install -y libwebkit2gtk-4.1-0 libappindicator3-1 gtk3 patchelf xdg-desktop-portal
```

### Fedora
```bash
sudo dnf install -y webkit2gtk4.1 libappindicator-gtk3 gtk3 xdg-desktop-portal
```

### Arch
```bash
sudo pacman -S --needed webkit2gtk-4.1 libappindicator-gtk3 gtk3 xdg-desktop-portal
```

### openSUSE
```bash
sudo zypper install -y webkit2gtk-4.1 libappindicator3 gtk3 xdg-desktop-portal
```

## 3. Instal AppImage
```bash
chmod +x AbsensiTracker-*.AppImage
./AbsensiTracker-*.AppImage
```

## 4. Instal .deb (Ubuntu/Debian)
```bash
sudo apt install ./absensi-tracker_*.deb
```

## 5. Sesi Linux yang disarankan
- Untuk fitur penuh (keyboard/mouse/app tracking akurat), login di sesi X11:
  - Logout
  - di login screen pilih gear icon
  - pilih "Ubuntu on Xorg" / X11 session
- Wayland native tetap bisa jalan, tetapi beberapa fitur bisa terbatas dan akan ada peringatan.

## 6. Izin input (Wayland, opsional)
Jika ingin tracking keyboard/mouse di Wayland:
```bash
sudo usermod -a -G input $USER
```
lalu restart komputer.

Catatan keamanan:
- Ini memberi akses baca ke semua input device.
- Jika tidak nyaman, gunakan sesi X11 tanpa izin tambahan.

## 7. Screenshot
- Wayland memerlukan xdg-desktop-portal.
- Saat pertama screenshot, mungkin muncul dialog izin. Izinkan untuk melanjutkan.
- Jika gagal, cek dependency portal sesuai DE:
  - GNOME: xdg-desktop-portal-gnome
  - KDE: xdg-desktop-portal-kde
  - wlroots: xdg-desktop-portal-wlr / xdg-desktop-portal-hyprland

## 8. Browser URL tracking
- Disarankan instal companion browser extension.
- Jika extension tidak aktif, aplikasi fallback ke judul window / AT-SPI (bisa terbatas).

## 9. Troubleshooting
- App tidak jalan: pastikan dependency webkit2gtk terpasang.
- Keyboard/mouse tidak terdeteksi: cek sesi X11 atau izin input.
- Screenshot gagal: cek xdg-desktop-portal dan backend sesuai DE.
- Active window tidak akurat di Wayland: gunakan X11 untuk akurasi penuh.

## 10. Uninstall
- AppImage: hapus file AppImage.
- .deb: `sudo apt remove absensi-tracker`
- .rpm: `sudo dnf remove absensi-tracker`
