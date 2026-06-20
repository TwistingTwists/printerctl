# printerctl

Composable CLI to print to a network printer reliably — over Wi-Fi
(`socket://…:9100`), because this Epson L3150's **USB path wedges mid-job**.
Dependency-free Rust; shells out to `qpdf` (page extraction) and `lp`/`lpstat`
(CUPS) for the actual printing.

## Four composable commands

| Step | Command | What it does |
|------|---------|--------------|
| 1. detect | `printerctl detect` | Scan the LAN, print IPs with the raw-print port (9100) open, one per line |
| 2. test | `printerctl test [IP]` | Exit 0 if reachable (auto-detects IP if omitted) |
| 3. one page | `printerctl page FILE.pdf N` | Extract page N, send it, wait for it to actually print |
| 4. range | `printerctl pages FILE.pdf A B` | Print A..B one at a time; stops if a page gets stuck |

`pages` composes `page`; both reuse the same options.

## Build

```sh
cargo build --release
# binary at target/release/printerctl
```

## Options (page / pages)

```
--queue NAME    CUPS queue (default: EPSON_L3150_net, or $PRINTERCTL_QUEUE)
--color         color instead of grayscale (default: grayscale)
--duplex        two-sided (default: single-sided)
--copies N      copies per page (default: 1)
--drain-secs N  max wait per page before declaring it stuck (default: 120)
```

`detect`/`test` also take `--port N` and `--timeout-ms N`.

## Examples

```sh
printerctl detect                          # -> 192.168.100.112
printerctl test                            # OK: 192.168.100.112:9100 reachable
printerctl page  'anc med art cul.pdf' 9
printerctl pages 'anc med art cul.pdf' 10 12

# compose: only print if reachable
printerctl test >/dev/null && printerctl pages doc.pdf 1 5
```

## Notes

- A page is sent only after the previous one **leaves the queue**, so a stall
  can never pile up jobs (the original USB failure mode).
- Defaults are grayscale, single-sided, one copy.
- One-time setup of the network queue this targets:
  ```sh
  sudo lpadmin -p EPSON_L3150_net -E \
    -v socket://192.168.100.112:9100 \
    -P /private/etc/cups/ppd/EPSON_L3150_Series.ppd \
    -o ColorModel=Gray -o sides=one-sided
  ```
