import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [
  route("/", "routes/landingPage.tsx"),
  route("sessions/:id", "routes/session.tsx"),
] satisfies RouteConfig;
