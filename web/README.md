# browsPriv web frontend

React + TypeScript (Vite) frontend for the browsPriv clinical trial search
and match API. Pages: Search, Match and About, with hash-based routing and
no router dependency. See `docs/logs/CP18-web.md` for the v1 search scope and
`docs/logs/CP18.md` for match mode and the About page.

## Run

```sh
npm install
npm run dev      # http://localhost:5173
```

The API base URL defaults to `http://localhost:8080` and can be overridden
with `VITE_API_BASE` (read at dev/build time):

```sh
VITE_API_BASE=https://api.example.org npm run dev
```

## Checks

```sh
npm run lint
npm test
npm run build
```
