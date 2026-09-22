import { useEffect, useState, type PropsWithChildren } from "react";
import { Navigate } from "react-router";
import type { Session } from "@supabase/supabase-js";
import { supabase } from "../library/supabase.js";

export default function ProtectedRoute({
  children,
}: PropsWithChildren) {
  const [session, setSession] = useState<Session | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    async function checkSession() {
      const {
        data: { session },
      } = await supabase.auth.getSession();

      setSession(session);
      setLoading(false);
    }

    checkSession();

    const {
      data: { subscription },
    } = supabase.auth.onAuthStateChange((_event, session) => {
      setSession(session);
      setLoading(false);
    });

    return () => subscription.unsubscribe();
  }, []);

  if (loading) {
    return null;
  }

  if (!session) {
    return <Navigate to="/landingpage" replace />;
  }

  return children;
}