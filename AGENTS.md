# Working on rsdraw

## Third-party materials

- Do not take or use screenshots of the hosted tldraw editor as development references, even for a one-time comparison or a local file. This applies to manual and automated browser sessions.
- Follow the current [tldraw.com terms](https://github.com/tldraw/tldraw/blob/main/apps/dotcom/client/TERMS_OF_SERVICE.md), especially sections 4 and 5. Do not scrape, reverse engineer, or visually replicate the hosted editor. Describe interaction requirements in your own words from published documentation or user feedback, then test them in rsdraw using original fixtures.
- Keep screenshots out of version control. For rsdraw rendering tests, use a temporary directory or the ignored `target/` directory.
- The [tldraw SDK license](https://github.com/tldraw/tldraw/blob/main/LICENSE.md) is separate from the hosted service terms. Check the applicable license and permission for the intended use before bringing in third-party code, examples, artwork, or fonts. If permission is unclear, use an independently created alternative or obtain permission.
- For third-party materials added to a release, record the upstream source, version, copyright and license in [the provenance notes](docs/provenance.md) or the dependency inventory. Preserve required notices and review compatibility with rsdraw’s GPL-3.0-or-later license.

## Distribution

Build the web release from its published source revision. Open **Source & licenses** in the packaged editor and verify that the matching source archive, font licenses, freehand notice, Rust runtime notices and dependency licenses resolve. Keep the corresponding source accessible while distributing the binary. For a native binary release, review the dependencies and notices for that target separately.
