# Original firmware layout

Read from the verified backup of 2026-12-24.

| Part | Flash | Size | Notes |
|---|---|---|---|
| Stage 1 | `0x000000` | `0x871C` | loaded by the ROM at RAM `0x800000`; header `SUPERNNC` at `0x20` |
| File table | `0x010100` | 4 entries of 32 bytes | length, 0, first page (256 bytes), -1, name |
| `PROG` | `0x010200` | `0xC679C` | the application, runs at `0x829000`, entry `0x8884AA` (Thumb) |
| `VOICE` | `0x0D6A00` | `0xBD100` | |
| `codepage` | `0x193B00` | `0x216CC` | |
| `PROFILE` | `0x1B5200` | `0x10000` | |
| Free | from `0x1C5200` | about 2.2 MB | all `FF` |

The base `0x829000` comes from the calls into stage 1: 1143 of them land on function starts, against 1 for the next best base.

The application is larger than the RAM and does not run from a flash window as on the Timebox Evo; it is probably loaded on demand through the MMU (not confirmed).
