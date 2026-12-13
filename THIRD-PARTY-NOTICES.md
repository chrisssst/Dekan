# Third-party notices

Dekan's own source code is licensed under the [MIT License](LICENSE). This file lists the third-party
components Dekan uses or depends on and the terms they come with.

## Dekan license

```text
MIT License

Copyright (c) 2026 Dekan

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Bullet source

The Bullet 1.20 source included in Dekan 2.5 is Copyright (c) 2026 Isllan Toso.
Its original MIT license is reproduced below.
See [UPSTREAM-NOTICE.md](UPSTREAM-NOTICE.md) for integration provenance.

```text
MIT License

Copyright (c) 2026 Isllan Toso

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Rust crates

`dekan.exe` statically links open-source Rust crates from [crates.io](https://crates.io). Every crate in the
dependency graph uses a permissive license, except the Slint interface toolkit (below). The accepted set is
enforced in CI by `cargo deny` (see `deny.toml`):

| License | Crates (approx.) |
| --- | --- |
| MIT and/or Apache-2.0 (dual or single) | ~175 |
| Unicode-3.0 | 19 |
| BSD-3-Clause, BSD-2-Clause, 0BSD | 5 |
| ISC | 5 |
| Zlib | 4 |
| CDLA-Permissive-2.0 (Mozilla CA bundle via `webpki-roots`) | 2 |
| BSL-1.0 | 2 |
| Unlicense, CC0-1.0 or MIT-0 (as an option) | 4 |

For the exact list with versions and license texts, run:

```powershell
cargo deny list          # every crate and its license
cargo tree --edges normal --target x86_64-pc-windows-msvc
```

The Apache-2.0 and BSD licenses require their copyright notices to travel with binaries. Those notices are
included in each crate's source, which is available from crates.io at the versions pinned in `Cargo.lock`.

## Other components

| Component | Use | License |
| --- | --- | --- |
| [Slint](https://slint.dev) (`slint`, `i-slint-*`) | Draws Dekan's windows; linked into `dekan.exe` | Slint Royalty-free License 2.0 (chosen from `GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0`); attribution is the "Made with Slint" badge on the project page |
| [Inno Setup](https://jrsoftware.org/isinfo.php) | Builds the Windows installer | Inno Setup License (permissive) |
| `relay-worker` dev tooling (`wrangler`, `typescript`, `@cloudflare/workers-types`) | Build and deploy only; not shipped to users | MIT / Apache-2.0 |

## Reference projects

The upstream MIT source is identified above. The maintainer-supplied native bridge
payloads in `vendor/native` are packaged with their provenance and pinned hashes.
Other components retain their own terms; Dekan's MIT license does not replace them.

## Trademarks

League of Legends and Riot Games are trademarks or registered trademarks of Riot Games, Inc. Dekan is not
affiliated with, endorsed or sponsored by Riot Games.
