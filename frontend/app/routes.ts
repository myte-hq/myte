import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [
  index("routes/landing-page.tsx"),
  route("sessions/:id", "routes/session.tsx"),
  route("auth", "routes/auth-page.tsx"),
  route("onboarding", "routes/onboarding.tsx"),
  route("users/:id", "routes/profile.tsx"),
  route("users/:id/sessions", "routes/user-sessions.tsx"),
  route("users/:id/characters", "routes/user-characters.tsx"),
  route("users/:id/edit", "routes/edit-profile.tsx")
] satisfies RouteConfig;
