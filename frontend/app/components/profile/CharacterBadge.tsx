interface CharacterBadgeProps {
    character: {
        id: string;
        character_id: string;
        image: string;
    }
}

export default function CharacterBadge({character}: CharacterBadgeProps) {
    return (
        <section className=" flex flex-col w-80 items-center overflow-hidden">
            <div className="flex border-4 border-black w-3/5 justify-center rounded-t-2xl h-50 overflow-hidden">
                <img 
                src={character.image}
                alt={character.character_id}
                className="w-full h-full object-cover object-[center_25%]"
                />
            </div>
            <div className="banner w-full h-20">
                <p className="text-center text-xl text-black">{character.character_id ?? "Char Name"}</p>
            </div>
        </section>
    )
}