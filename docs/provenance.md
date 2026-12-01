# rsdraw provenance

## Handwriting and other fonts

The Draw text style uses **Shantell Sans**, a typeface based on Shantell Martin’s handwriting. The distributed font credits Shantell Martin, Stephen Nixon and Anya Danilova as designers and Arrow Type as manufacturer. Its copyright is held by the Shantell Sans Project Authors. The original rsdraw setup copied the font directly from Arrow Type’s font repository. Only the filename changed. [Shantell Sans project](https://github.com/arrowtype/shantell-sans)

The [text renderer](../crates/rsdraw_core/src/text.rs) embeds the following files. Each binary and each accompanying license in [assets/fonts](../assets/fonts) matched the corresponding Git object in the linked upstream revision byte for byte on 2026-12-01. These revisions identify reproducible copies of the inputs.

| Use | Font version from binary | File at upstream revision | License shipped with rsdraw |
| --- | --- | --- | --- |
| Draw | Shantell Sans 1.011 | [Google Fonts variable build](https://github.com/arrowtype/shantell-sans/blob/43932aa9375e60fbcb930b0f865f2f60eae9d206/fonts/shantell_sans-for-googlefonts/ShantellSans%5BBNCE%2CINFM%2CSPAC%2Cwght%5D.ttf) | [Shantell Sans OFL](../assets/fonts/ShantellSans-OFL.txt) |
| Sans | IBM Plex Sans Medium 3.005 | [Sans TTF](https://github.com/IBM/plex/blob/2f9ba1b25957d958db71a849e85d72e3ecfb845a/packages/plex-sans/fonts/complete/ttf/IBMPlexSans-Medium.ttf) | [IBM Plex OFL](../assets/fonts/IBMPlex-OFL.txt) |
| Serif | IBM Plex Serif Medium 3.006 | [Serif TTF](https://github.com/IBM/plex/blob/2f9ba1b25957d958db71a849e85d72e3ecfb845a/packages/plex-serif/fonts/complete/ttf/IBMPlexSerif-Medium.ttf) | [IBM Plex OFL](../assets/fonts/IBMPlex-OFL.txt) |
| Mono | IBM Plex Mono Medium 2.005 | [Mono TTF](https://github.com/IBM/plex/blob/2f9ba1b25957d958db71a849e85d72e3ecfb845a/packages/plex-mono/fonts/complete/ttf/IBMPlexMono-Medium.ttf) | [IBM Plex OFL](../assets/fonts/IBMPlex-OFL.txt) |
| Editor UI | Inter 4.001 | [Inter variable TTF](https://github.com/rsms/inter/blob/353b61b9f4430d5f420d56605a6e7993e0941470/docs/font-files/InterVariable.ttf) | [Inter OFL](../assets/fonts/Inter-OFL.txt) |

IBM Plex credits Mike Abbink, Paul van der Laan and Pieter van Rosmalen. The three files retain their embedded IBM copyrights. Inter credits Rasmus Andersson and the Inter Project Authors. All five font files retain their original Open Font License 1.1 metadata. The IBM license reserves the name “Plex.” The OFL permits embedding and redistribution subject to its conditions, including preserving the copyright and license. [SIL Open Font License FAQ](https://openfontlicense.org/ofl-faq/)

Run `shasum -a 256 assets/fonts/*.ttf` from the repository root to compare the distributed bytes.

```text
98fbd727aae340b236955879dabed4d991aac9e8e90b3b2a67ce4a59221cc97c  assets/fonts/IBMPlexMono-Medium.ttf
331c8639d7598b2cde62a911a71db195e30cb655cd6bdf2e324a7e984955f907  assets/fonts/IBMPlexSans-Medium.ttf
bab252b4f84ca9e409fc39410099fb481635b25628b5687524d657853ab07ed7  assets/fonts/IBMPlexSerif-Medium.ttf
4989b125924991b90d05b2d16e0e388c48f7d5bb8b30539bbf9c755278d0ccaf  assets/fonts/InterVariable.ttf
d98a7913853f78d71aa0b86daf66b5eddb5a3266c07bfd51ef70632b88c41084  assets/fonts/ShantellSans-Variable.ttf
```

## Drawing code and visual references

The original development prompt linked tldraw.com and linebender.org and asked for a Rust rewrite that matched the public editor closely. The session records opening the public tldraw editor and capturing a screenshot as a visual reference. The recorded tool calls we reviewed showed no reads of the tldraw source repository. The toolbar icons are defined as Rust paths in rsdraw. The README screenshot matches the image produced by rsdraw’s own `the_showcase_renders` test. This account covers the available development record and the assets in this checkout. [Toolbar paths](../crates/rsdraw/src/icons.rs) · [Showcase test](../crates/rsdraw/src/app.rs) · [Screenshot](screenshot.png)

The pressure-sensitive ink outline implementation credits the method used by Steve Ruiz’s **perfect-freehand**. That library carries an MIT license, copyright 2021 Stephen Ruiz Ltd. A copy of the upstream notice accompanies rsdraw. [rsdraw ink implementation](../crates/rsdraw_core/src/freehand.rs) · [Shipped MIT notice](../web/license-supplements/perfect-freehand/LICENSE) · [Upstream license](https://github.com/steveruizok/perfect-freehand/blob/main/LICENSE)
