import { NavLink } from "react-router"
import type { Color } from "./ColorPicker";

interface SessionCardProps {
  session: {
    id: string;
    title: string;
    image: string;
    content: string;
    campaign_color?: string;
    character_id: string;
};
hover: boolean;
}

const COLOR_VALUES: Record<Color, string> = {
    red: "#8B3A3A",      // Deep burgundy
    blue: "#2C5282",     // Muted blue
    green: "#4E5B49",    // Forest green
    purple: "#5A3E7A",   // Deep purple
    yellow: "#C9A961",   // Gold/tan
    black: "#1A1A1A",    // Deep black
};

function isColor(value: string | undefined): value is Color {
    return value !== undefined && value in COLOR_VALUES;
}



export default function SessionCard ({session, hover}: SessionCardProps) {
    const sessionColor = isColor(session.campaign_color)
        ? session.campaign_color
        : "red";

    return (
        <NavLink
            to={`/sessions/${session.id}`}
            className={hover ? "nav-link" : ""}
        >
            <section 
                style={{ backgroundColor: COLOR_VALUES[sessionColor] }}
                className="rounded-2xl border-12 border-black w-86 aspect-5/7 flex flex-col items-start justify-start"
            >
                <h1 className="w-11/12 mx-auto my-1">{session.title}</h1>
                <div className="flex flex-col w-11/12 items-center mx-auto gap-2">
                    <div className="border-4">
                        <img src={session.image ?? "https://unsplash.it/800/500"} alt="" />
                    </div>
                    <div className="flex justify-between w-full">
                        <p className="">Session</p>
                        <img src="/wizard.svg" alt="" className="w-12 h-6"/>
                    </div>
                    <div 
                        style={{ 
                            backgroundColor: "#4B5563",
                            borderWidth: "8px",
                            borderColor: "#374151" 
                        }} 
                        className="py-1 px-2 h-40 w-full"
                    >
                        <p>{session.content ?? "Placeholder Description"}</p>
                    </div>
                    <p className="text-l">{session.character_id ?? "Char name"}</p>
                </div>
            </section>
        </NavLink>
    )
}