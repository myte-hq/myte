import type { Route } from "./+types/profile";
import { useParams, useLoaderData } from "react-router";
import ProtectedRoute from "~/components/ProtectedRoute";
import ProfileSideBar from "~/components/profile/ProfileSideBar";

export function meta({ }: Route.MetaArgs) {
  return [
    { title: "Myte" },
    { name: "description", content: "Myte profile" },
  ];
}

export async function loader({ params }: Route.LoaderArgs) {
  const id = params.id;

  if (!id) {
    throw new Response("Missing user id", { status: 400 });
  }

  const base = import.meta.env.VITE_API_BASE || "";

  const [userRes] = await Promise.all([
    fetch(`${base}/users/${id}`),
  ]);

  if (!userRes.ok) {
    throw new Response("Failed to load user", { status: userRes.status });
  }

  const userBody = await userRes.json();

  return {
    first_name: userBody.user?.[0]?.first_name ?? null,
    last_name: userBody.user?.[0]?.last_name ?? null,
    username: userBody.user?.[0]?.username ?? null,
  };
}

export default function Profile() {
    const { id } = useParams();
    const { first_name, last_name, username } = useLoaderData<typeof loader>();

    return (
        <ProtectedRoute>
            <section className="h-full flex">
                <ProfileSideBar activeSection="overview" userId={id}/>
                <section className="flex justify-center items-center h-full gap-4 w-4/5">
                    <div className=" flex flex-col text-center">
                        <h1 className="text-4xl">Userprofile med id:</h1>
                        <p className="text-4xl">{id}</p>
                    </div>
                    <div>
                        <p>Firstname: {first_name}</p>
                        <p>Lastname: {last_name}</p>
                        <p>Username: {username}</p>
                    </div>
                </section>
            </section>
        </ProtectedRoute>
    )
}