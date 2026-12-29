# browsPriv static frontend image.
#
# Stage 1 builds the Vite bundle with Node; stage 2 serves web/dist through
# nginx as a non-root user on port 8080. The nginx config is written inline so
# this stays a single file: /api/ and /healthz proxy to the compose `server`
# service, everything else falls back to index.html for client-side routing.
#
#   docker build -f docker/web.Dockerfile -t browspriv-web .

# syntax=docker/dockerfile:1

# ---------------------------------------------------------------------------
# Build stage
# ---------------------------------------------------------------------------
# Pin the Node minor line. A floating `node:18-alpine` tag can change on any
# rebuild; the exact patch line moves only when this file is edited.
FROM node:18.20-alpine AS build

WORKDIR /app

# Lockfile first: npm ci is reproducible and cached until dependencies change.
COPY web/package.json web/package-lock.json ./
RUN npm ci

# Copy only the build inputs, never the host `node_modules` (or a stale dist),
# so `npm ci` above stays the lockfile-exact install and the build cannot pick
# up modules the lockfile does not name.
COPY web/index.html web/vite.config.ts web/eslint.config.js \
     web/tsconfig.json web/tsconfig.app.json web/tsconfig.node.json ./
COPY web/src ./src
COPY web/public ./public
COPY web/scripts ./scripts
RUN npm run build

# ---------------------------------------------------------------------------
# Runtime stage
# ---------------------------------------------------------------------------
# Pinned nginx minor line; this image only serves static files and proxies.
FROM nginx:1.27.4-alpine AS runtime

# Minimal unprivileged nginx config: port 8080 (no privileged bind), pid and
# temp paths under /tmp, proxy to the server service, SPA fallback.
RUN mkdir -p /tmp/nginx \
    && chown nginx:nginx /tmp/nginx \
    && cat > /etc/nginx/nginx.conf <<'EOF'
worker_processes 1;
pid /tmp/nginx.pid;
error_log /dev/stderr warn;

events {
    worker_connections 1024;
}

http {
    include /etc/nginx/mime.types;
    default_type application/octet-stream;
    access_log /dev/stdout;
    sendfile on;

    client_body_temp_path /tmp/nginx/client_temp;
    proxy_temp_path /tmp/nginx/proxy_temp;
    fastcgi_temp_path /tmp/nginx/fastcgi_temp;
    uwsgi_temp_path /tmp/nginx/uwsgi_temp;
    scgi_temp_path /tmp/nginx/scgi_temp;

    server {
        listen 8080;
        server_name _;
        root /usr/share/nginx/html;
        index index.html;

        location /api/ {
            proxy_pass http://server:8080;
            proxy_http_version 1.1;
            proxy_set_header Host $host;
            proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
            proxy_set_header X-Forwarded-Proto $scheme;
        }

        location = /healthz {
            proxy_pass http://server:8080;
        }

        location / {
            # $uri/index.html (not $uri/) serves prerendered route shells
            # directly: a directory match would 301-redirect to the container
            # port, which is wrong behind the published host port.
            try_files $uri $uri/index.html /index.html;
        }
    }
}
EOF

COPY --from=build /app/dist /usr/share/nginx/html

# The nginx image ships an `nginx` user; run as it and skip the root entrypoint.
USER nginx

EXPOSE 8080

ENTRYPOINT ["nginx", "-g", "daemon off;"]
