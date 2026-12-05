# Maintainer: Shariq <reachsharique777@gmail.com>
pkgname=rtop
pkgver=0.1.0
pkgrel=1
pkgdesc="Keyboard-driven terminal system monitor written in Rust"
arch=('x86_64')
url="https://github.com/ShariqRS/RustLens"
license=('MIT')
depends=('glibc' 'gcc-libs')
source=("${pkgname}-${pkgver}-x86_64-linux.tar.gz::${url}/releases/download/v${pkgver}/${pkgname}-${pkgver}-x86_64-linux.tar.gz")
sha256sums=('5eb39609199e81d010642293b5de763b98141fd838b863a6c6f47323f24241bf')

package() {
  install -Dm755 "${srcdir}/rtop" "${pkgdir}/usr/bin/rtop"
}
