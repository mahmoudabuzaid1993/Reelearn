import type { Metadata } from "next";
import { PacksView } from "@/features/packs/packs-view";

export const metadata: Metadata = { title: "Topic packs" };

export default function PacksPage() {
  return <PacksView />;
}
