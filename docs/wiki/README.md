# KOELSCH wiki sources

This folder holds Markdown pages for the KOELSCH GitHub wiki. The pages use GitHub wiki conventions:

- `Home.md` is the wiki landing page.
- `_Sidebar.md` is the navigation sidebar shown on every page.
- `_Footer.md` is the footer shown on every page.
- Other files are wiki pages. Links between pages use the page name without `.md`, such as `[Installation](Installation)`.

## Publish the pages

GitHub wikis live in their own repository, separate from the main source repository. GitHub creates that repository after the wiki has at least one page:

1. Open the repository's **Wiki** tab on GitHub and create the first page once (for example, a placeholder Home page).
2. Clone the wiki repository and copy the page files into it:

```bash
git clone https://github.com/TheRealDimas/koelsch.wiki.git koelsch-wiki
cp docs/wiki/Home.md docs/wiki/_Sidebar.md docs/wiki/_Footer.md \
   docs/wiki/Installation.md docs/wiki/Launcher-Guide.md \
   docs/wiki/Graphics-and-Performance.md docs/wiki/Controls-and-Camera.md \
   docs/wiki/Mods-and-Saves.md docs/wiki/Configuration-and-Environment.md \
   docs/wiki/Command-Line.md docs/wiki/Linux.md docs/wiki/Troubleshooting.md \
   docs/wiki/Building-from-Source.md docs/wiki/Architecture.md \
   docs/wiki/Contributing.md koelsch-wiki/
cd koelsch-wiki
git add .
git commit -m "docs: add wiki pages"
git push
```

The push replaces the placeholder Home page with `Home.md`. Do not copy this `README.md` into the wiki; it is only a publishing note.

## Keep the pages current

Update these pages when a release changes user-facing behavior, paths, environment variables, commands or supported hardware. Keep public prose in clean-room wording: say "the game" or "the title" and do not include personal paths, private reports, game files or unpublished build details.
