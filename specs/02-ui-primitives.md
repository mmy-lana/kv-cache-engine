## 1. Design Tokens — High-Tech Terminal Aesthetic

Monospace everywhere, phosphor accents on near-black, CRT scanlines and subtle glow. Mobile-first.

```css
/* frontend/src/styles/theme.css — Tailwind v4 @theme mapping */
@import "tailwindcss";

@theme {
  /* Surfaces — deep terminal darks */
  --color-bg: #05070a;            /* app background */
  --color-surface: #0a0f14;       /* panels */
  --color-surface-raised: #10161d;/* modals, focused panels */
  --color-border: #1b2733;
  --color-border-bright: #2a3b4d;

  /* Phosphor accents */
  --color-phosphor: #00ff9c;      /* primary green — values, success, live indicators */
  --color-phosphor-dim: #0d8a58;
  --color-cyan: #38e1ff;          /* secondary — keys, links, focus */
  --color-cyan-dim: #1a7a94;
  --color-amber: #ffc857;         /* warnings, TTL nearing expiry */
  --color-red: #ff4f5e;           /* errors, deletes, CAS conflicts */
  --color-violet: #b18cff;        /* JSON null/bool leaf type */

  /* Text */
  --color-text: #c8e6dd;
  --color-text-muted: #5f7a72;

  /* Typography — monospace everywhere */
  --font-mono: "JetBrains Mono", "IBM Plex Mono", ui-monospace, SFMono-Regular, Menlo, monospace;
  --font-sans: var(--font-mono);  /* intentionally aliased: the entire UI is monospace */

  --text-micro: 0.6875rem;  /* 11px — meta/labels */
  --text-terminal: 0.8125rem; /* 13px — default terminal text */
  --text-body: 0.9375rem;   /* 15px — JsonTree leaves */

  /* Glow / scanline support */
  --glow-phosphor: 0 0 8px rgb(0 255 156 / 0.45);
  --glow-cyan: 0 0 8px rgb(56 225 255 / 0.45);
  --glow-red: 0 0 8px rgb(255 79 94 / 0.5);
  --scanline-opacity: 0.06;
  --radius-terminal: 2px;         /* sharp, CRT-ish corners */

  --animate-blink: blink 1.06s step-end infinite;
  --animate-sweep: sweep 6s linear infinite;
}

@keyframes blink { 50% { opacity: 0; } }
@keyframes sweep { from { transform: translateY(-100%); } to { transform: translateY(100vh); } }
```

Effect utilities (defined once, reused via `@utility` or component classes):

- `.scanlines`: fixed overlay, `repeating-linear-gradient(0deg, transparent 0 2px, rgb(255 255 255 / var(--scanline-opacity)) 2px 3px)`, `pointer-events: none`, behind content, hidden under `prefers-reduced-motion`.
- `.glow-green` / `.glow-cyan` / `.glow-red`: `box-shadow: var(--glow-*)` plus a 1px text-shadow of the same color at 40% alpha for text elements.
- `.crt-flicker`: 120 ms opacity micro-flicker on boot splash only; disabled for reduced motion.
- Focus ring: 2px solid `--color-cyan` + `--glow-cyan`, never removed.

## 2. Responsive Behavior (mobile-first breakpoints)

| Width | Layout rules |
|---|---|
| **360 px** | Single column. TerminalInput full-width sticky bottom (mobile command bar); KeyList and JsonTree stack vertically with tab switcher (Keys / Value / Stats). Base font 13 px. |
| **390 px** | Same as 360; StatChip grid moves 2-up. Safe-area insets respected (`env(safe-area-inset-*)`). |
| **430 px** | StatChip grid 3-up where labels fit; tab switcher gains inline TTL countdown badges. |
| **768 px** | Split-pane: KeyList (left, 280 px) + JsonTree detail (right); TerminalInput docks top. Touch targets still ≥ 44 px (tablet touch). |
| **1024 px+** | Three-zone: KeyList (280 px) + explorer (flex) + Stats inspector rail (320 px, collapsible); max content width 1600 px centered. |

Cross-cutting: no horizontal overflow at any width; `overflow-x-auto` allowed only inside code/value panes; hit areas ≥ **44×44 px** (padding extends visual size if needed); `aria-*` on all icon-only buttons; live regions announce cache-op results for screen readers.

## 3. Atomic Component Signatures

All components are typed React function components in `frontend/src/components/ui/`; props are the contract.

```tsx
// Button — variants map to terminal glow language
type ButtonProps = {
  variant?: 'primary' | 'ghost' | 'danger' | 'cyan';   // primary=phosphor, danger=red glow
  size?: 'sm' | 'md';                                   // md guarantees 44px min height
  loading?: boolean;
  disabled?: boolean;
  type?: 'button' | 'submit';
  onClick?: (e: React.MouseEvent<HTMLButtonElement>) => void;
  children: React.ReactNode;
  'aria-label'?: string;
} & Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, 'type' | 'onClick'>;

// TerminalInput — command bar with prompt char, history, autocomplete hints
type TerminalInputProps = {
  value: string;
  onChange: (v: string) => void;
  onSubmit: (command: string) => void;             // enter key; trims, never empty-submits
  history: string[];                                // ↑/↓ cycles; component keeps its cursor index internally
  prompt?: string;                                  // default 'kv>'
  placeholder?: string;                             // default "SET key <json> [ttl] | GET key | …"
  busy?: boolean;                                   // shows blinking block cursor as spinner
  errorShake?: boolean;                             // red flash on rejected command
  autoFocus?: boolean;
};

// KeyList — live key index with TTL countdowns and glob filter input
type KeyListProps = {
  keys: KeyInfoDto[];
  selectedKey: string | null;
  onSelect: (key: string) => void;
  onDelete?: (key: string) => void;                 // renders inline 44px delete affordance when provided
  nowMs: number;                                    // drives TTL countdown rendering (from a shared clock)
  filter: string;                                   // glob string applied client-side to backend result
  onFilterChange: (f: string) => void;
  loading?: boolean;
  emptyState?: React.ReactNode;                     // default EmptyState with hint text
};

// JsonTree — recursive JSON explorer (core of the explorer feature)
type JsonTreeProps = {
  data: JsonValue;
  rootKey?: string;                                 // label for root node; omit hides root row
  defaultExpandDepth?: number;                      // default 2
  highlightPath?: string | null;                    // dotted path (e.g. "user.tags.0") ring-highlighted
  onCopyPath?: (path: string) => void;              // renders copy affordance per node when provided
  prevData?: JsonValue | null;                      // when present, changed leaves get amber flash diff
  maxRenderNodes?: number;                          // default 500; beyond → virtualized window
  className?: string;
};

// StatChip — single metric tile with optional trend
type StatChipProps = {
  label: string;                                    // e.g. 'HIT RATIO'
  value: string | number;                           // pre-formatted
  unit?: string;                                    // e.g. '%', 'MB', 'keys'
  trend?: number | null;                            // delta vs previous sample; colors sign
  accent?: 'phosphor' | 'cyan' | 'amber' | 'red';   // glow + border color
  sparkline?: number[];                             // rolling window, inline SVG, phosphor stroke
  loading?: boolean;                                // shimmer placeholder
  onClick?: () => void;                             // makes chip a 44px+ actionable tile
};

// Panel — bordered surface with terminal title bar
type PanelProps = {
  title: string;
  right?: React.ReactNode;                          // header actions
  scrollable?: boolean;                             // body gets overflow-y-auto
  tone?: 'default' | 'focused';                     // focused adds border-bright + cyan glow
  children: React.ReactNode;
};

// Toast — envelope-error/success surface
type ToastProps = { id: string; tone: 'ok' | 'error' | 'warn'; message: string; detail?: string; onDismiss: (id: string) => void };

// Badge / Spinner / EmptyState — minimal supporting atoms
type BadgeProps = { tone: 'green' | 'cyan' | 'amber' | 'red' | 'muted'; children: React.ReactNode };
type SpinnerProps = { label?: string };                          // blinking block cursor ▍ + label
type EmptyStateProps = { icon?: string; title: string; hint?: string; action?: React.ReactNode };
```

Interaction rules: JsonTree rows are 32 px tall on desktop, 44 px on < 768 px; every expand/collapse toggle is a button with `aria-expanded`; copy-path uses the Clipboard API with a toast confirmation; TTL countdowns tick via one shared `requestAnimationFrame`-throttled clock, not per-row timers.

---
