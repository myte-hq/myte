import { FiStar } from "react-icons/fi"

type DungeonMasterProps = {
  avatar?: string | null
}

export default function DungeonMaster({
  avatar = "/images/dungeon-master.png",
}: DungeonMasterProps) {
  return (
    <div className="flex-none">
      <div className="flex flex-col">
        <h2 className="font-serif text-2xl text-center">Dungeon Master</h2>
        <div className="flex justify-center">
          <div className="h-25 w-25 overflow-hidden rounded-full bg-muted-foreground">
            {avatar ? (
              <img src={avatar} alt="Dungeon Master" className="h-full w-full object-cover" />
            ) : (
              <div className="h-full w-full bg-muted" />
            )}
          </div>
        </div>

        <p className="text-center font-serif text-lg">Your storytelling Assistant</p>
      </div>
    </div>
  )
}
