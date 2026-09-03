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
    hover: boolean;
}

export default function SessionCardHolder ({sessions, hover}: SessionCardHolderProps) {
    return (
        <div className="flex m-8 h-full gap-4 overflow-auto items-center">
            {sessions.map((session) => (
                <SessionCard key={session.id} session={session} hover={hover} />
            ))}
        </div>
    )
}