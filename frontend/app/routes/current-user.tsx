// routes/current-user.tsx
import { redirect } from "react-router";
import { supabase } from "~/library/supabase";

export async function clientLoader() {
  const {
    data: { user },
  } = await supabase.auth.getUser();

  if (!user) {
    throw redirect("/landingpage");
  }

  throw redirect(`/users/${user.id}`);
}