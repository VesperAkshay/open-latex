// Tiered dark elevation hierarchy (Antigravity-inspired, 4pt/8pt IDE grid)
pub(super) const BG_CANVAS: u32 = 0x111319; // Level 0: deepest editor canvas
pub(super) const BG_SURFACE: u32 = 0x161922; // Level 1: Explorer & Preview panels
pub(super) const BG_CHROME: u32 = 0x1B1F2B; // Level 2: TitleBar, toolbar, bottom panel
pub(super) const BG_ACTIVE: u32 = 0x242A3A; // Elevated pills & hover/active chips
pub(super) const BORDER: u32 = 0x272C3A; // Subtle 1px hairline border
pub(super) const ACCENT: u32 = 0x6C8CFF; // Calm blue-indigo accent
pub(super) const ACCENT_SOFT: u32 = 0x1F2842; // Soft active selection fill
pub(super) const SEL_BG: u32 = 0x2A3B66; // Editor text selection background
pub(super) const TEXT_PRIMARY: u32 = 0xE1E4EC; // High-emphasis text (no harsh #FFFFFF)
pub(super) const TEXT_MUTED: u32 = 0x9099AD; // Secondary UI labels
pub(super) const TEXT_DIM: u32 = 0x5E6679; // Line numbers & subtle metadata
pub(super) const OK_GREEN: u32 = 0x34D399;
pub(super) const ERR_RED: u32 = 0xF87171;
pub(super) const PAPER: u32 = 0xFFFFFF; // PDF page sheet only

// LaTeX syntax highlighting palette (dark IDE)
pub(super) const SYN_COMMENT: u32 = 0x6B7385;
pub(super) const SYN_CMD: u32 = 0x7AA2F7;
pub(super) const SYN_MATH: u32 = 0x73DACA;
pub(super) const SYN_BRACE: u32 = 0xBB9AF7;
pub(super) const SYN_AMP: u32 = 0xE0AF68;
