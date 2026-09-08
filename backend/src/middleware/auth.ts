import { createClient, type User } from "@supabase/supabase-js";
import type { Context, MiddlewareHandler } from "hono";

const supabase = createClient(
    process.env.SUPABASE_URL!,
    process.env.SUPABASE_ANON_KEY!
);

export type AppEnv = {
  Variables: {
    user: User
  }
}

export const requireAuth: MiddlewareHandler<AppEnv> = async (c, next) => {
    const header = c.req.header("Authorization");
    const token = header?.startsWith("Bearer")
        ? header.slice(7)
        : undefined;

    if(!token) {
        return c.json({ error: "Missing authorization token"}, 401);
    }

    const { data, error } = await supabase.auth.getUser(token);

    if (error || !data.user) {
        return c.json({ error: "Invalid token"}, 401);
    }

    c.set("user", data.user)
    await next()
}