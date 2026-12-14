import { useEffect, useState } from 'react';

interface Props {
    name: string;
    iconUrl: string | null;
}

export default function AppIcon({ name, iconUrl }: Props) {
    const [failed, setFailed] = useState(false);

    useEffect(() => {
        setFailed(false);
    }, [iconUrl]);

    if (iconUrl && !failed) {
        return (
            <img
                src={iconUrl}
                alt=""
                data-app-icon="image"
                onError={() => setFailed(true)}
                className="h-8 w-8 shrink-0 rounded-md border border-[#e3e3e0] object-contain dark:border-[#2a2a27]"
            />
        );
    }

    const initial = Array.from(name.trim())[0]?.toLocaleUpperCase() ?? '?';
    return (
        <span
            aria-hidden="true"
            data-icon-fallback="true"
            className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-[#e3e3e0] bg-[#f3f2ee] text-sm font-semibold text-[#4b4b47] dark:border-[#2a2a27] dark:bg-[#222220] dark:text-[#c9c8c2]"
        >
            {initial}
        </span>
    );
}
