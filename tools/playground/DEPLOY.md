<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Eris Margeta Kurdali -->
# Deploying the dctx website and playground

For the operator. Nothing here runs automatically. `$DEPLOY` is the SSH target of the Dokploy host
(for example `user@host`); every path on that host is under `/srv/sites/`. Run from the repository root
of the commit you deploy.

## 0. Build and verify one revision

Use the full history of the intended release checkout. Commit source changes before refreshing the
captures and content dates. Set `DCTX_DENY_LIST` to the publisher's private list outside the checkout.

```sh
python3 -m venv tools/website/.venv && tools/website/.venv/bin/pip install -r tools/website/requirements.txt
cargo build --locked --release -p dctx-cli
export DCTX_BIN="$PWD/target/release/dctx-cli"
tools/website/.venv/bin/python tools/website/capture.py
tools/website/.venv/bin/python tools/website/capture.py --llms
tools/website/.venv/bin/python tools/website/build.py --refresh-dates
tools/website/.venv/bin/python tools/website/build.py
tools/website/.venv/bin/python tools/website/check.py --working-tree
```

Review and commit any generated changes. Run `tools/website/.venv/bin/python tools/website/check.py`
against that commit. Require `PASS: 0 errors` and keep its `website/build.json` for verification.

## 1. Build the playground image context

```sh
tools/playground/build-dist.sh        # static musl dctx + dctx-play, samples, openapi.json, Dockerfile
(cd tools/playground && cargo test --locked)
cat tools/playground/dist/VERSION     # match root VERSION and the selected commit
```

Needs the `x86_64-unknown-linux-musl` Rust target and a musl C compiler for sqlite (`musl-gcc`, or `zig`
through `tools/playground/musl-cc.sh`, which the script picks up by itself).

## 2. Upload (site, nginx config, playground context)

The nginx config was not syntax-checked on the build host (no nginx there). Check it first on any Docker host:

```sh
docker run --rm -v "$PWD/tools/playground/nginx.conf:/etc/nginx/conf.d/default.conf:ro" --add-host dctx-play:127.0.0.1 nginx:1.27-alpine nginx -t
```

```sh
SHA=$(git rev-parse --short HEAD)
rsync -a --checksum --delete --chmod=D755,F644 --exclude .gitignore website/ "$DEPLOY:/srv/sites/dctx.next/"
ssh "$DEPLOY" "mkdir -p /srv/sites/dctx-nginx /srv/sites/dctx-play"
rsync -a --chmod=F644 tools/playground/nginx.conf "$DEPLOY:/srv/sites/dctx-nginx/default.conf"
rsync -a --delete tools/playground/dist/ "$DEPLOY:/srv/sites/dctx-play.next/"
ssh "$DEPLOY" "cd /srv/sites && { [ -d dctx ] && mv dctx dctx.prev-$SHA; true; } && mv dctx.next dctx \
  && { [ -d dctx-play ] && mv dctx-play dctx-play.prev; true; } && mv dctx-play.next dctx-play \
  && ls -dt dctx.prev-* | tail -n +4 | xargs -r rm -rf"
```

## 3. Dokploy

One Compose app (`dctx`) with the services in `tools/playground/compose.yaml`: paste the file, then Deploy
(or Redeploy). The domain `www.dctx.internet.technology` points to `dctx-site`, port 80; the bare host keeps
its existing 301 to www. nginx serves the site and proxies `/api/` to `dctx-play:8080`; the playground needs
no domain of its own. nginx starts and serves the site even while `dctx-play` is down.

Recreate the `dctx-site` container after swapping site directories or replacing the mounted
`default.conf`. A running bind mount can keep serving the previous directory or file across
an nginx reload. Confirm the new container serves the intended revision below.

## 4. Verify

```sh
curl -sI https://dctx.internet.technology/ | head -3                  # 301 to https://www.dctx.internet.technology/
curl -sI https://www.dctx.internet.technology/ | grep -iE '^(HTTP|content-security-policy|strict-transport|cache-control)'
python3 - <<'PY'
import hashlib, json, pathlib, urllib.request
expected = json.loads(pathlib.Path("website/build.json").read_text())
def fetch(path):
    with urllib.request.urlopen("https://www.dctx.internet.technology/" + path, timeout=15) as result:
        return result.read()
if json.loads(fetch("build.json")) != expected:
    raise SystemExit("Served revision differs from this release")
for path, digest in expected["crawler_sha256"].items():
    if hashlib.sha256(fetch(path)).hexdigest() != digest:
        raise SystemExit(f"Stale content at /{path}")
print("Verified crawler files for", expected["build_id"])
PY
curl -sI https://www.dctx.internet.technology/assets/$(ls website/assets | grep '^site\.' ) | grep -i cache-control   # immutable
curl -sI https://www.dctx.internet.technology/llms.txt | grep -i content-type   # text/plain; charset=utf-8
curl -s https://www.dctx.internet.technology/api/v1/health         # dctx must match root VERSION
tools/playground/smoke.sh https://www.dctx.internet.technology
ssh "$DEPLOY" "docker stats --no-stream | grep dctx-play; docker image ls | grep dctx-play"   # memory under 192 MiB; image size
```

Use the release copy of `build.json` as the reference. An older site may still have a consistent
set of crawler files and matching hashes in its own manifest.

## 5. Rollback

```sh
ssh "$DEPLOY" "cd /srv/sites && mv dctx dctx.bad && mv \$(ls -dt dctx.prev-* | head -1) dctx"
ssh "$DEPLOY" "cd /srv/sites && mv dctx-play dctx-play.bad && mv dctx-play.prev dctx-play"   # then Redeploy in Dokploy
```

Recreate `dctx-site` after the swap and rerun the verification from the restored release checkout.

## Optional hardening

The playground container needs only inbound traffic from nginx. dctx makes no network calls (the release
check traces every verb), and the image has no shell or curl. If the Dokploy network allows it, attach
`dctx-play` to an internal-only network shared with `dctx-site` instead of `dokploy-network`.
