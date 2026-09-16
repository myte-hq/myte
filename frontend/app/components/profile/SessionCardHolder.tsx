import SessionCard from "./SessionCard";
import AddSessionCard from "./AddSessionCard";

export interface Session {
    id: string;
    title: string;
    image: string;
    content: string;
    campaign_color?: string;
    character_id: string;
}

interface SessionCardHolderProps {
    sessions: Session[];
    isLink: boolean;
    selectedSessionId?: string | null;
    showAddSession?: boolean;
    onSessionClick?: (session: Session) => void;
}

export default function SessionCardHolder ({
    sessions,
    isLink, 
    selectedSessionId,
    showAddSession = false,
    onSessionClick,
}: SessionCardHolderProps) {
      const shouldShowAddSession = showAddSession || sessions.length === 0;

    return (
        <div className="flex m-8 h-full gap-4 overflow-y-auto items-center">
            {sessions.map((session) => (
                <SessionCard 
                    key={session.id} 
                    session={session} 
                    isLink={isLink}
                    isSelected={session.id === selectedSessionId}
                    onSessionClick={onSessionClick}
                />
            ))}
            {shouldShowAddSession && <AddSessionCard />}
        </div>
    )
}