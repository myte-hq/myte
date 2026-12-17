import { type RouteConfig, index, route } from "@react-router/dev/routes";

export default [
  index("routes/LandingPage.tsx"),
  route("sessions/:id", "routes/Session.tsx"),
  route("sessions/:id/world-index", "routes/SessionCampaign.tsx"),
] satisfies RouteConfig;
