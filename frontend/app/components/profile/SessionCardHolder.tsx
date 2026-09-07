import SessionCard from "./SessionCard";
import AddSessionCard from "./AddSessionCard";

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
    showAddSession?: boolean;
}

export default function SessionCardHolder ({
    sessions, 
    hover,
    showAddSession = true,
}: SessionCardHolderProps) {
    return (
        <div className="flex m-8 h-full gap-4 overflow-auto items-center">
            {sessions.map((session) => (
                <SessionCard key={session.id} session={session} hover={hover} />
            ))}
            {showAddSession && <AddSessionCard />}
        </div>
    )
}