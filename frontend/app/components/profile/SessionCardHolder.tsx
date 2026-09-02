import SessionCard from "./SessionCard";

interface Session {
    id: string;
    title: string;
    image: string;
    description: string;
    color?: string;
    character: string;
}

interface SessionCardHolderProps {
    sessions: Session[];
}

export default function SessionCardHolder ({sessions}: SessionCardHolderProps) {
    return (
        <div className="flex flex-wrap m-8 h-full gap-4 overflow-auto">
            {sessions.map((session) => (
                <SessionCard key={session.id} session={session} />
            ))}
        </div>
    )
}