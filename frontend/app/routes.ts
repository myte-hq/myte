import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [
  index("routes/landingPage.tsx"),
  route("sessions/:id", "routes/session.tsx"),
  route("auth", "routes/authPage.tsx"),
  route("onboarding", "routes/onboarding.tsx"),
  route("users/:id", "routes/profile.tsx")
] satisfies RouteConfig;
