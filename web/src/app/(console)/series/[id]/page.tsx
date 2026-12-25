import type { Metadata } from "next";
import { SeriesEditor } from "@/features/series/series-editor";

export const metadata: Metadata = { title: "Series" };

export default async function SeriesDetailPage({ params }: { params: Promise<{ id: string }> }) {
  const { id } = await params;
  return <SeriesEditor seriesId={id} />;
}
