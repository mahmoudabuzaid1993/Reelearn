import type { Metadata } from "next";
import { SeriesView } from "@/features/series/series-view";

export const metadata: Metadata = { title: "Series" };

export default function SeriesPage() {
  return <SeriesView />;
}
