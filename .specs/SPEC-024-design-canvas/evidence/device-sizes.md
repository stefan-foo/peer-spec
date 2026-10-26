# Device sizes of the size control (SPEC-024 D3, REQ-175.1)

Re-checked on 2026-10-25 before building T1.5. Sizes are portrait CSS pixels (width × height). Vendor pages
were not machine-readable (Apple's Layout page returns only its title through a fetch), so each size is checked
against the panel's native resolution and scale factor, which the vendors do publish, and against the third-party
viewport tables (yesviz, whatismyscreensize).

| Name | Size | Basis | Result |
|---|---|---|---|
| iPhone SE | 375 × 667 | 750 × 1334 at 2x | kept |
| iPhone 16 | 393 × 852 | 1179 × 2556 at 3x | kept |
| iPhone 16 Pro, iPhone 17, iPhone 17 Pro | 402 × 874 | 1206 × 2622 at 3x | kept (iPhone 17 shares the 16 Pro panel size) |
| iPhone Air | 420 × 912 | 1260 × 2736 at 3x | kept |
| iPhone 16 Pro Max, iPhone 17 Pro Max | 440 × 956 | 1320 × 2868 at 3x | kept |
| Pixel 10 | 412 × 924 | 1080 × 2424 at 2.625x | kept; one table lists 360 × 808, which assumes a non-default display size |
| Galaxy S26, Galaxy S25 | 360 × 780 | both tables agree | kept |
| Galaxy S26 Ultra | 412 × 891 | 1440 × 3120 at 3.5x (the S25 Ultra's default) | kept; one table lists 480 × 1040, which assumes 3x and is not Samsung's default scale |
| iPad mini | 744 × 1133 | 1488 × 2266 at 2x | kept |
| iPad 11-inch | 820 × 1180 | 1640 × 2360 at 2x | kept |
| iPad Pro 11-inch (M4) | 834 × 1210 | 1668 × 2420 at 2x | kept (older iPad Pro 11-inch models are 834 × 1194) |
| iPad Pro 13-inch (M4) | 1032 × 1376 | 2064 × 2752 at 2x | kept (the older 12.9-inch is 1024 × 1366) |
| Laptop | 1280 × 800 | generic | kept |
| Desktop | 1440 × 900 | generic | kept |
| Full HD | 1920 × 1080 | generic | kept |

Not confirmed against a physical device or emulator: Pixel 10, Galaxy S26 and S26 Ultra (new models; the
scale factors are the previous generation's defaults). `desktop/src/features/design/designSizes.ts` holds the list;
change it there if a vendor source disagrees.
