# Maintainer: olal3
pkgname=ani-es-rs
pkgver=0.1.4
pkgrel=1
pkgdesc="Cliente de anime en terminal para jkanime.net"
arch=('x86_64')
url="https://github.com/olalekanob6/ani-es-rs"
license=('MIT')
depends=('mpv' 'fzf')
makedepends=('cargo')
# Pin the v0.1.4 source while the release tag is unpublished.
_commit=67ba20cf03fa4294a61f7644d72f3e7e15117075
source=("$pkgname-$pkgver.tar.gz::https://github.com/olalekanob6/ani-es-rs/archive/$_commit.tar.gz")
sha256sums=('e6550be83849b0b3727bbafdc5537ed69ece75837c69361084931927162ef328')

build() {
  cd "$srcdir/$pkgname-$_commit"
  cargo build --release --locked
}

package() {
  cd "$srcdir/$pkgname-$_commit"
  install -Dm0755 "target/release/$pkgname" "$pkgdir/usr/bin/$pkgname"
  install -Dm0644 README.md "$pkgdir/usr/share/doc/$pkgname/README.md"
  install -Dm0644 config.example.toml "$pkgdir/usr/share/doc/$pkgname/config.example.toml"
  install -Dm0644 LICENSE "$pkgdir/usr/share/licenses/$pkgname/LICENSE"
}
