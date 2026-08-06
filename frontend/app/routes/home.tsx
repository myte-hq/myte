import type { Route } from "./+types/home";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte prototype" },
  ];
}

export default function Home() {
  return <></>;
}
