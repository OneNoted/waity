# Local infrastructure

Everything runs on rootless podman. All tools are pinned in `mise.toml`.

```sh
mise install
mise run up     # emulator, state bucket, kind cluster + Flux, waity image
mise run e2e    # join 127.0.0.1:25565 as "Alex" with the example client
mise run down   # destroy the cluster, remove the emulator
```

`mise run --help` lists the individual steps (`emulator:*`, `infra:{bootstrap,plan,apply,destroy}`, `image`). Every task is idempotent. Run `tofu` through mise (`mise x -- tofu ...`) so it sees the pinned version and environment.

## Layout

```
bootstrap/  state bucket in the emulator (local state, gitignored)
cluster/    kind cluster + Flux Operator + FluxInstance (state in the bucket)
bin/        docker shim, see below
```

```
podman ─ waity-aws (moto :4566)  <- tofu state bucket "waity-tofu-state"
       └ waity-control-plane (kind) :30565 <- 127.0.0.1:25565
            flux-system: flux-operator -> FluxInstance -> GitRepository (OneNoted/waity @ git_branch)
                                                             -> Kustomization deploy/k8s/overlays/local
```

- `bootstrap` creates the bucket (versioning, SSE, public access block). It must keep local state: it creates the thing that stores state.
- `cluster` uses the S3 backend with native locking (`use_lockfile`, no DynamoDB). Variables: `git_branch` (default `rust-rewrite`), `flux_version`, `node_image`, ports.
- Flux pulls from GitHub, not from your working tree: push the branch before expecting the overlay to reconcile. `image` loads `localhost/waity:local` straight into the node.
- The kubeconfig is written to `cluster/.kube/config` and exported as `KUBECONFIG` by mise.

## Caveats

- **moto is in memory.** Restarting or removing `waity-aws` loses the state bucket and the cluster state. `mise run infra:bootstrap` recreates the bucket, but the existing kind cluster is then orphaned: `mise run down` (which runs `kind delete cluster --name waity`) before the next `up`. The bootstrap module refreshes its local state, so it recovers by itself.
- **moto is not AWS.** Only S3 is used. Do not take bucket-level behavior here as proof of how real S3 behaves.
- **The `docker` shim.** The `tehcyx/kind` provider ignores `KIND_EXPERIMENTAL_PROVIDER` and picks docker whenever `docker -v` succeeds, but there is no usable daemon. `bin/docker` (prepended to `PATH` by mise) fails, so kind falls through to podman. Remove it if you have a working docker.
- Rootless podman needs cgroup v2 with `cpu memory pids` delegated to the user.
