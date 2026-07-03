# Maintainer: UBIG <admin@ubig.id>
pkgname=absensi-tracker
pkgver=0.1.0
pkgrel=1
pkgdesc='UBIG Activity Tracker - Aplikasi monitoring aktivitas karyawan'
arch=('x86_64')
url='https://gitlab.ubig.id'
license=('MIT')
depends=('gtk3' 'webkit2gtk-4.1' 'libayatana-appindicator')
makedepends=('rust' 'cargo' 'nodejs' 'npm' 'pkgconf')
source=("${pkgname}-${pkgver}.tar.gz::https://gitlab.ubig.id/ubig2026/absensi/absensi-desktop/-/archive/v${pkgver}/absensi-desktop-v${pkgver}.tar.gz")
sha256sums=('SKIP')

build() {
    cd "${srcdir}/absensi-desktop-v${pkgver}"
    npm install
    npm run tauri build
}

package() {
    cd "${srcdir}/absensi-desktop-v${pkgver}"

    # Binary
    install -Dm755 src-tauri/target/release/absensi-tracker \
        "${pkgdir}/usr/bin/absensi-tracker" || \
    install -Dm755 src-tauri/target/release/tauri-app \
        "${pkgdir}/usr/bin/absensi-tracker"

    # Desktop entry
    install -Dm644 /dev/stdin "${pkgdir}/usr/share/applications/${pkgname}.desktop" <<EOF
[Desktop Entry]
Name=Absensi Tracker
Comment=UBIG Activity Tracker
Exec=absensi-tracker
Icon=absensi-tracker
Terminal=false
Type=Application
Categories=Office;Utility;
EOF

    # Icon (use 128x128 if available)
    if [ -f src-tauri/icons/128x128.png ]; then
        install -Dm644 src-tauri/icons/128x128.png \
            "${pkgdir}/usr/share/icons/hicolor/128x128/apps/${pkgname}.png"
    fi
}
