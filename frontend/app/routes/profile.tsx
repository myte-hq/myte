import { useParams } from "react-router";

export default function Profile() {
    const { id } = useParams();

    return (
        <section className="flex justify-center items-center h-full">
            <div className="text-center">
                <h1 className="text-4xl">Userprofile med id:</h1>
                <p className="text-4xl">{id}</p>
            </div>
        </section>
    )
}