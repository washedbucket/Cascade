//! Product-type design reasoning, after UI UX Pro Max: a request names a kind of product ("a spa booking site", "a
//! crypto dashboard"), and the matching rule gives a starting design system (style, palette, type pairing, page
//! pattern, effects) plus the mistakes that kind of product must avoid, before any code is written. The chosen system
//! is kept in the project memory as the project's design master, so later sessions and pages stay consistent.

pub struct Rule {
    pub product: &'static str,
    pub keywords: &'static [&'static str],
    pub style: &'static str,
    /// Primary, secondary, accent, background, text.
    pub palette: [&'static str; 5],
    pub fonts: (&'static str, &'static str),
    pub pattern: &'static str,
    pub effects: &'static str,
    pub avoid: &'static str,
}

pub const RULES: &[Rule] = &[
    Rule {
        product: "bank or fintech app",
        keywords: &["bank", "banka", "fintech", "payment", "ödeme", "wallet", "cüzdan", "loan", "kredi"],
        style: "trust-first minimalism, dense but calm data",
        palette: ["#0B3D91", "#1F6FEB", "#12B886", "#F7F9FC", "#0F172A"],
        fonts: ("Inter", "IBM Plex Mono"),
        pattern: "value proposition, security proof (licences, encryption), product tour, fees table, sign-up",
        effects: "subtle number count-ups, skeleton loading, no bouncy motion",
        avoid: "AI purple/pink gradients, playful illustrations on money screens, hidden fees, low-contrast grey text on amounts",
    },
    Rule {
        product: "crypto or trading dashboard",
        keywords: &["crypto", "kripto", "trading", "borsa", "exchange", "portfolio", "portföy", "binance", "token"],
        style: "dark data terminal, high information density",
        palette: ["#F0B90B", "#1E2329", "#0ECB81", "#0B0E11", "#EAECEF"],
        fonts: ("Inter", "JetBrains Mono"),
        pattern: "watchlist, price chart, order book, positions, alerts",
        effects: "flash on price change (green up, red down), tabular figures, live tick without layout shift",
        avoid: "red/green as the only signal (add arrows), proportional digits in prices, decorative gradients over charts",
    },
    Rule {
        product: "healthcare or clinic",
        keywords: &[
            "health", "sağlık", "clinic", "klinik", "doctor", "doktor", "hospital", "hastane", "patient", "hasta",
            "medical", "tıbbi",
        ],
        style: "accessible soft clinical, generous whitespace",
        palette: ["#0E7490", "#38BDF8", "#22C55E", "#F8FAFC", "#0F172A"],
        fonts: ("Source Sans 3", "Source Serif 4"),
        pattern: "find care / book, services, doctors with credentials, insurance, contact",
        effects: "calm fades only, large touch targets",
        avoid: "alarming reds outside real alerts, tiny text, stock photos of smiling doctors as the main content, dark patterns around consent",
    },
    Rule {
        product: "wellness, spa or beauty",
        keywords: &[
            "spa",
            "wellness",
            "beauty",
            "güzellik",
            "salon",
            "yoga",
            "massage",
            "masaj",
            "meditation",
            "meditasyon",
        ],
        style: "soft UI, organic shapes, airy",
        palette: ["#A3B18A", "#DAD7CD", "#C9A227", "#FBF8F3", "#3A3A3A"],
        fonts: ("Cormorant Garamond", "Inter"),
        pattern: "hero with booking, treatments with prices, testimonials, gallery, location",
        effects: "slow parallax, soft shadows, gentle hover lifts",
        avoid: "neon colors, dense tables, aggressive pop-ups, harsh black backgrounds",
    },
    Rule {
        product: "e-commerce store",
        keywords: &[
            "shop",
            "store",
            "mağaza",
            "e-commerce",
            "eticaret",
            "e-ticaret",
            "product page",
            "ürün",
            "cart",
            "sepet",
            "checkout",
        ],
        style: "product-first clean grid",
        palette: ["#111827", "#2563EB", "#F59E0B", "#FFFFFF", "#111827"],
        fonts: ("Inter", "Inter"),
        pattern: "search and categories, featured products, social proof, product grid, trust badges, cart drawer",
        effects: "image zoom on hover, add-to-cart feedback, sticky buy bar on mobile",
        avoid: "carousels as the only navigation, hidden shipping costs, fake scarcity timers",
    },
    Rule {
        product: "SaaS landing page",
        keywords: &["saas", "startup", "landing", "pricing", "fiyatlandırma", "b2b", "platform"],
        style: "crisp modern product marketing",
        palette: ["#4F46E5", "#0EA5E9", "#22C55E", "#FFFFFF", "#0F172A"],
        fonts: ("Inter", "Inter"),
        pattern: "hero with one CTA and product shot, logos, three benefits, feature deep-dives, pricing, FAQ, final CTA",
        effects: "scroll-triggered reveals once, product UI screenshots over illustrations",
        avoid: "more than one primary CTA per section, generic 3D blobs, walls of feature icons",
    },
    Rule {
        product: "developer tool",
        keywords: &["developer", "api", "sdk", "cli", "devtool", "documentation", "docs", "dokümantasyon"],
        style: "technical, code-forward, dark or light with mono accents",
        palette: ["#0F172A", "#22D3EE", "#A3E635", "#0B1120", "#E2E8F0"],
        fonts: ("Geist", "Geist Mono"),
        pattern: "one-line install, code sample, how it works, integrations, docs link, changelog",
        effects: "copy buttons on code, terminal typing once, no heavy animation",
        avoid: "marketing fluff above the install command, screenshots of code instead of text",
    },
    Rule {
        product: "analytics or admin dashboard",
        keywords: &["dashboard", "admin", "panel", "analytics", "analiz", "kpi", "report", "rapor", "crm"],
        style: "data-dense neutral, card grid",
        palette: ["#2563EB", "#64748B", "#F97316", "#F8FAFC", "#0F172A"],
        fonts: ("Inter", "JetBrains Mono"),
        pattern: "KPI row, primary chart, breakdown table, filters, recent activity",
        effects: "skeletons, chart tooltips, no decorative motion",
        avoid: "pie charts with more than five slices, 3D charts, color as the only legend",
    },
    Rule {
        product: "education or course platform",
        keywords: &[
            "education",
            "eğitim",
            "course",
            "kurs",
            "learn",
            "öğren",
            "school",
            "okul",
            "student",
            "öğrenci",
            "lesson",
            "ders",
        ],
        style: "friendly structured, progress-centric",
        palette: ["#7C3AED", "#06B6D4", "#F59E0B", "#FFFDF7", "#1F2937"],
        fonts: ("Nunito", "Inter"),
        pattern: "outcome promise, course catalog, curriculum, instructor, reviews, enroll",
        effects: "progress bars, celebratory micro-moments on completion",
        avoid: "childish styling for adult learners, video-only content without transcripts",
    },
    Rule {
        product: "restaurant or food",
        keywords: &[
            "restaurant",
            "restoran",
            "cafe",
            "kafe",
            "food",
            "yemek",
            "menu",
            "menü",
            "bakery",
            "fırın",
            "delivery",
        ],
        style: "warm editorial, photography-led",
        palette: ["#9A3412", "#F59E0B", "#65A30D", "#FFF7ED", "#292524"],
        fonts: ("Playfair Display", "Inter"),
        pattern: "hero dish photo, menu with prices, reservation, hours and map, reviews",
        effects: "image-first layout, sticky reserve button",
        avoid: "PDF-only menus, autoplay music, low-res photos",
    },
    Rule {
        product: "real estate",
        keywords: &["real estate", "emlak", "property", "konut", "rent", "kira", "apartment", "daire", "house", "ev"],
        style: "premium clean with large imagery",
        palette: ["#1E3A8A", "#0EA5E9", "#D97706", "#FFFFFF", "#111827"],
        fonts: ("DM Serif Display", "Inter"),
        pattern: "search with filters, map and list, listing cards, listing detail with gallery, agent contact",
        effects: "map-list sync on hover, gallery lightbox",
        avoid: "missing prices, tiny photos, filters that reset on back",
    },
    Rule {
        product: "travel or booking",
        keywords: &[
            "travel",
            "seyahat",
            "hotel",
            "otel",
            "flight",
            "uçuş",
            "tour",
            "tur",
            "booking",
            "rezervasyon",
            "trip",
            "gezi",
        ],
        style: "immersive photography with a strong search bar",
        palette: ["#0369A1", "#F97316", "#10B981", "#F8FAFC", "#0F172A"],
        fonts: ("Poppins", "Inter"),
        pattern: "search hero, destinations, deals, itinerary or map, reviews, booking flow",
        effects: "map pins, date picker native on mobile",
        avoid: "surprise fees at the last step, hidden cancellation terms",
    },
    Rule {
        product: "portfolio or personal site",
        keywords: &[
            "portfolio",
            "portföy sitesi",
            "personal site",
            "kişisel",
            "resume",
            "cv",
            "özgeçmiş",
            "photographer",
            "fotoğrafçı",
        ],
        style: "editorial, typographic, one strong idea",
        palette: ["#111111", "#E11D48", "#FACC15", "#FAFAF9", "#111111"],
        fonts: ("Fraunces", "Inter"),
        pattern: "name and one-line positioning, selected work, case studies, about, contact",
        effects: "page transitions, hover reveals on work",
        avoid: "skill percentage bars, generic templates, auto-playing reels",
    },
    Rule {
        product: "game or entertainment",
        keywords: &[
            "game", "oyun", "gaming", "esports", "music", "müzik", "festival", "event", "etkinlik", "concert", "konser",
        ],
        style: "bold expressive, high contrast",
        palette: ["#7C3AED", "#EC4899", "#22D3EE", "#0A0A0F", "#F5F5F5"],
        fonts: ("Space Grotesk", "Inter"),
        pattern: "trailer or key art hero, features, media, community, call to play or buy",
        effects: "motion-rich but respects prefers-reduced-motion",
        avoid: "unreadable text over video, motion without a reduced-motion fallback",
    },
    Rule {
        product: "legal or government",
        keywords: &[
            "legal",
            "hukuk",
            "law",
            "avukat",
            "government",
            "devlet",
            "municipality",
            "belediye",
            "tax",
            "vergi",
        ],
        style: "plain-language institutional, accessibility first",
        palette: ["#1E3A8A", "#475569", "#B45309", "#FFFFFF", "#0F172A"],
        fonts: ("Public Sans", "Source Serif 4"),
        pattern: "task-first navigation, search, step-by-step guides, contact",
        effects: "none beyond focus and hover states",
        avoid: "jargon in headings, PDFs for essential forms, low contrast",
    },
    Rule {
        product: "AI product",
        keywords: &["ai", "yapay zeka", "chatbot", "assistant", "asistan", "llm", "agent"],
        style: "calm product UI showing real output",
        palette: ["#0F172A", "#6366F1", "#14B8A6", "#FFFFFF", "#0F172A"],
        fonts: ("Inter", "JetBrains Mono"),
        pattern: "what it does in one line, live example or demo, use cases, trust and privacy, pricing",
        effects: "streaming text demo, subtle gradients at most",
        avoid: "glowing brains and robot stock art, purple-pink gradient everything, claims without examples",
    },
    Rule {
        product: "nonprofit or charity",
        keywords: &["nonprofit", "charity", "bağış", "donation", "vakıf", "dernek", "volunteer", "gönüllü"],
        style: "human, story-led, warm",
        palette: ["#15803D", "#F59E0B", "#0EA5E9", "#FFFBEB", "#1C1917"],
        fonts: ("Merriweather", "Inter"),
        pattern: "mission, impact numbers, stories, donate with preset amounts, transparency",
        effects: "count-up impact stats once",
        avoid: "guilt-heavy imagery, donate buttons that hide the amount",
    },
    Rule {
        product: "productivity or mobile app",
        keywords: &[
            "mobile app",
            "mobil uygulama",
            "todo",
            "notes app",
            "productivity",
            "verimlilik",
            "habit",
            "alışkanlık",
            "calendar",
            "takvim",
        ],
        style: "native-feeling, platform conventions first",
        palette: ["#2563EB", "#10B981", "#F59E0B", "#FFFFFF", "#111827"],
        fonts: ("Inter", "Inter"),
        pattern: "one primary task per screen, bottom navigation, empty states that teach",
        effects: "spring transitions under 300 ms, haptics on completion",
        avoid: "custom controls where platform ones exist, hamburger menus hiding main sections",
    },
];

pub const CHECKLIST: &str = "Before delivering a UI, check: no emoji used as icons (use one icon set); every clickable thing has cursor: pointer and a visible keyboard focus state; body text meets 4.5:1 contrast in light and dark; motion respects prefers-reduced-motion; layouts hold at 375, 768, 1024 and 1440 px without horizontal scroll; touch targets are at least 44 px; images have alt text and fixed aspect ratios; loading, empty and error states exist.";

fn hits(rule: &Rule, prompt: &str) -> usize {
    let lower = prompt.to_lowercase();
    rule.keywords
        .iter()
        .filter(|k| {
            let k = k.to_lowercase();
            lower.match_indices(&k).any(|(at, _)| {
                let before = lower[..at].chars().next_back().is_none_or(|c| !c.is_alphanumeric());
                let after = lower[at + k.len()..].chars().next().is_none_or(|c| !c.is_alphanumeric());
                before && after
            })
        })
        .count()
}

/// The rule whose keywords the request names most, if any.
pub fn matching(prompt: &str) -> Option<&'static Rule> {
    RULES.iter().map(|r| (hits(r, prompt), r)).filter(|(n, _)| *n > 0).max_by_key(|(n, _)| *n).map(|(_, r)| r)
}

pub fn describe(rule: &Rule) -> String {
    format!(
        "Starting design system for a {}: style {}; palette primary {}, secondary {}, accent {}, background {}, text {}; type {} for headings with {} for body; page pattern: {}; effects: {}; avoid: {}.",
        rule.product,
        rule.style,
        rule.palette[0],
        rule.palette[1],
        rule.palette[2],
        rule.palette[3],
        rule.palette[4],
        rule.fonts.0,
        rule.fonts.1,
        rule.pattern,
        rule.effects,
        rule.avoid
    )
}

/// What a design request starts from: the project's saved design master when it has one, otherwise the matching
/// product rule with a request to save the chosen system as the master. The checklist comes with either.
pub fn brief(workspace: &std::path::Path, prompt: &str) -> String {
    let master = crate::brain::list(workspace).ok().and_then(|notes| {
        notes
            .into_iter()
            .find(|n| n.kind == crate::brain::Kind::Design && n.title.eq_ignore_ascii_case("Design system"))
    });
    let start = match (master, matching(prompt)) {
        (Some(note), _) => format!("This project already has a design system (project note #{}); follow it, and record a page that must differ as its own design note rather than drifting:\n{}", note.id, note.body.chars().take(3000).collect::<String>()),
        (None, Some(rule)) => format!("{} Adapt it to the brief rather than copying it. Once the system is settled, save it with project_note (kind design, title \"Design system\") so later pages follow it.", describe(rule)),
        (None, None) => "Once the design system is settled, save it with project_note (kind design, title \"Design system\") so later pages follow it.".to_string(),
    };
    format!("<design_brief>\n{start}\n{CHECKLIST}\n</design_brief>")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_product_rule_by_whole_words() {
        assert_eq!(
            matching("build a landing page for my beauty spa").map(|r| r.product),
            Some("wellness, spa or beauty")
        );
        assert_eq!(matching("kripto borsa paneli yap").map(|r| r.product), Some("crypto or trading dashboard"));
        assert!(matching("make the button blue").is_none());
        // "ai" must not match inside "detail".
        assert!(matching("show the detail view").is_none());
    }
}
