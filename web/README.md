# browsPriv web frontend

React + TypeScript (Vite) frontend for the browsPriv clinical trial search
API. See `docs/logs/CP18-web.md` for the v1 scope and bundle sizes.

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
