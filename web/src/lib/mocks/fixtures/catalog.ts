import type { Pack } from "@/lib/api/types";
import { IDS } from "./ids";

/** A series as the mock stores it; the reel details are joined in when it is read. */
export interface MockSeries {
  id: string;
  title: string;
  title_ar: string | null;
  description: string | null;
  status: "draft" | "published" | "archived";
  reel_ids: string[];
  created_at: string;
  updated_at: string;
}

export const seriesList: MockSeries[] = [
  {
    id: IDS.series.firstWeek,
    title: "First week in the store",
    title_ar: "الأسبوع الأول في المتجر",
    description: "What every new colleague needs before their first weekend shift.",
    status: "published",
    reel_ids: [IDS.reels.customerName, IDS.reels.spill, IDS.reels.refundDecision],
    created_at: "2026-11-20T09:00:00Z",
    updated_at: "2026-12-01T09:30:00Z",
  },
];

export interface MockPackReel {
  title: string;
  script: string;
  language: string;
  format: "lesson" | "decision";
}

/** A pack plus the snapshot it installs. */
export interface MockPack extends Pack {
  content: { topics: { name: string; name_ar: string | null; description: string | null; reels: MockPackReel[] }[]; series: string[] };
}

export const packs: MockPack[] = [
  {
    id: IDS.packs.retailEssentials,
    slug: "retail-essentials",
    name: "Retail essentials",
    name_ar: "أساسيات البيع بالتجزئة",
    description: "Opening the store, handling the till and closing up, for new shop-floor staff.",
    languages: ["ar", "en"],
    topic_count: 2,
    reel_count: 5,
    status: "published",
    open_to_all: true,
    price_halalas: 0,
    currency: "SAR",
    granted_to: [],
    installs: 3,
    created_at: "2026-11-02T08:00:00Z",
    updated_at: "2026-11-18T08:00:00Z",
    content: {
      topics: [
        {
          name: "Opening and closing",
          name_ar: "الفتح والإغلاق",
          description: "The first and last fifteen minutes of the day.",
          reels: [
            { title: "Lights, till, floor: the opening walk", script: "Walk the same loop every morning: lights, till float, floor. The same order every day means nothing is missed on a busy one.", language: "en", format: "lesson" },
            { title: "Count the float with a colleague", script: "Two people count the float, every time. One counts, one watches, both sign. It protects you as much as the store.", language: "en", format: "lesson" },
            { title: "A customer walks in at closing time", script: "The shutter is half down and someone walks in asking for one thing. Your colleague is already counting the till.", language: "en", format: "decision" },
          ],
        },
        {
          name: "At the till",
          name_ar: "عند الصندوق",
          description: "Payments, change and price checks.",
          reels: [
            { title: "Say the total, then the change", script: "Say the total out loud, then count the change back into the customer's hand. Mistakes are caught before they leave.", language: "en", format: "lesson" },
            { title: "The price on the shelf is lower", script: "The shelf says 19, the till says 24. The customer is holding the shelf label and the queue is watching.", language: "en", format: "decision" },
          ],
        },
      ],
      series: ["Your first day on the shop floor"],
    },
  },
  {
    id: IDS.packs.foodSafety,
    slug: "food-safety-basics",
    name: "Food safety basics",
    name_ar: "أساسيات سلامة الغذاء",
    description: "Hand washing, cold chain and allergens for anyone who handles food.",
    languages: ["ar", "en", "ur"],
    topic_count: 1,
    reel_count: 2,
    status: "draft",
    open_to_all: false,
    price_halalas: 0,
    currency: "SAR",
    granted_to: [IDS.otherTenant],
    installs: 0,
    created_at: "2026-12-05T08:00:00Z",
    updated_at: "2026-12-05T08:00:00Z",
    content: {
      topics: [
        {
          name: "Food safety",
          name_ar: "سلامة الغذاء",
          description: "The few rules that prevent most problems.",
          reels: [
            { title: "Twenty seconds at the sink", script: "Twenty seconds with soap, every time you change task. Gloves do not replace it; they go on clean hands.", language: "en", format: "lesson" },
            { title: "The fridge door was left open", script: "You open up and the dairy fridge door is ajar. The display reads nine degrees and the delivery is due in ten minutes.", language: "en", format: "decision" },
          ],
        },
      ],
      series: [],
    },
  },
  {
    id: IDS.packs.customerService,
    slug: "customer-service",
    name: "Customer service",
    name_ar: "خدمة العملاء",
    description: "Greeting, complaints and refunds at the counter. A paid pack.",
    languages: ["ar", "en"],
    topic_count: 1,
    reel_count: 2,
    status: "published",
    open_to_all: true,
    price_halalas: 100_000,
    currency: "SAR",
    granted_to: [],
    installs: 0,
    created_at: "2026-12-10T08:00:00Z",
    updated_at: "2026-12-10T08:00:00Z",
    content: {
      topics: [
        {
          name: "At the counter",
          name_ar: "عند المنضدة",
          description: "The first minute with a customer, and the hard ones.",
          reels: [
            { title: "Look up, then greet", script: "Look up before you speak. A customer who is seen waits more patiently than one who is only heard.", language: "en", format: "lesson" },
            { title: "A refund without a receipt", script: "The customer wants their money back and has no receipt. The queue behind them is growing.", language: "en", format: "decision" },
          ],
        },
      ],
      series: [],
    },
  },
];
