function required(value: string | undefined, name: string): string {
  if (!value) {
    throw new Error(`Required env var ${name} is missing. Check frontend/.env`)
  }
  return value
}

// Static property access is required: Vite only replaces import.meta.env.X
// when the key is a literal. Dynamic access breaks in production builds.
export const API_BASE = required(
  import.meta.env.VITE_API_BASE,
  "VITE_API_BASE",
)
export const SUPABASE_URL = required(
  import.meta.env.VITE_SUPABASE_URL,
  "VITE_SUPABASE_URL",
)
export const SUPABASE_ANON_KEY = required(
  import.meta.env.VITE_SUPABASE_ANON_KEY,
  "VITE_SUPABASE_ANON_KEY",
)
