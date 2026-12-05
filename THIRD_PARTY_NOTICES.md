# Protocol references

This fork is based on [whatthebaud/vara-by-ear](https://github.com/whatthebaud/vara-by-ear),
upstream commit `39a44cf6b509f615146f44797affc557debb9d03`, under the root MIT license.

The desktop VarAC parser is an independent receive-only implementation of the
protocol layouts. It contains no active session engine, response generation,
rig control, or transmit code. Dependency licenses are retained with their
respective packages. The existing Python decoder retains its root LICENSE.

## macOS runtime distribution

The downloadable arm64 application includes CPython 3.11.18 from
[Astral python-build-standalone](https://github.com/astral-sh/python-build-standalone/releases/tag/20261201),
asset `cpython-3.11.18+20261201-aarch64-apple-darwin-install_only_stripped.tar.gz`
(SHA256 `8397e5fe7591681a0634ecaf77667dd0ed318929ffbe7c913551f4983d16c9e2`).
The runtime's Python license is retained at
`Contents/Resources/python/lib/python3.11/LICENSE.txt`. CPython's bundled
third-party notices are included there as supplied by its distribution.

Pinned decoder packages are listed in `requirements-lock.txt`. Their wheel
license files remain in `Contents/Resources/python/lib/python3.11/site-packages/`
under the respective `.dist-info` directories (including bundled BLAS/LLVM and
libsndfile notices where supplied). Rust dependency versions are pinned in
`Cargo.lock`; they are statically linked into the GUI. Release archives also
include a generated Rust dependency license inventory.
