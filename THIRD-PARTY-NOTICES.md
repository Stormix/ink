# Third-party notices

Ink's own code is distributed under the [GNU Affero General Public License, version 3 only](LICENSE). Third-party work retains its original terms.

## Desktop and command-line tools

The [dependency inventory](licenses/dependencies.txt) lists the locked packages for Windows x64 and Apple Silicon, including build tools. It groups identical notices and includes the upstream licenses for Rune, the Inter typeface, QuickJS and the libraries used to render, import and export artwork.

The editor also includes these assets.

| Asset | License and attribution |
| --- | --- |
| [Lucide](https://lucide.dev/) | [ISC and MIT for Feather-derived icons](crates/ink-paths/src/icons/LUCIDE-LICENSE.txt) |
| [Phosphor Fill](https://phosphoricons.com/) | [MIT](crates/ink-paths/src/icons/PHOSPHOR-LICENSE.txt) |
| [Familjen Grotesk](https://github.com/Familjen-Sthlm/Familjen-Grotesk) | [SIL Open Font License 1.1](crates/ink-desktop/assets/fonts/FamiljenGrotesk-OFL.txt) |

Installed copies keep the license texts beside the programs on Windows or in `Ink.app/Contents/Resources` on macOS. In those folders the dependency file is named `dependencies.txt`. Source for each release is available under its matching tag at <https://github.com/Stormix/ink>.

## Website

The website serves Familjen Grotesk, Inter and JetBrains Mono under the SIL Open Font License 1.1. The [font notices](apps/web/public/licences.txt) are served at `/licences.txt`.

## Contributor tooling

The [verification maintenance guide](.agents/skills/maintain-verification-skill/SKILL.md) adapts material from [t3-pstack](https://github.com/chhoumann/t3-pstack) under its [MIT license](licenses/t3-pstack-MIT.txt).
