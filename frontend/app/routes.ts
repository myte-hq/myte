import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [
  index("routes/current-user.tsx"),

  route("users", "routes/users-layout.tsx", [
    route(":id", "routes/profile.tsx"),
  ]),
  route("/landingpage", "routes/landing-page.tsx"),
  route("sessions/:id", "routes/session.tsx"),
  route("auth", "routes/auth-page.tsx"),
  route("onboarding", "routes/onboarding.tsx"),
  route("users/:id/sessions", "routes/user-sessions.tsx"),
  route("users/:id/characters", "routes/user-characters.tsx"),
  route("users/:id/edit", "routes/edit-profile.tsx")
] satisfies RouteConfig;
