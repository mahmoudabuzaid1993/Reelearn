import type { Metadata } from "next";
import { ProfilesView } from "@/features/profiles/profiles-view";

export const metadata: Metadata = { title: "Learner profiles" };

export default function ProfilesPage() {
  return <ProfilesView />;
}
