import { lazy, useContext } from 'react';
import { useTranslation } from 'react-i18next';
import { AppUpdateContext } from '../../contexts/AppUpdateContext';
import Button from '../Button';
import './albumSleeve.css';
import './LibraryWelcome.css';

const AddMusicFoldersPrompt = lazy(() => import('../MusicFoldersPage/AddMusicFoldersPrompt'));

const LibraryWelcome = ({ onImported }: { onImported: () => void }) => {
  const { t } = useTranslation();
  const { changePromptMenuData } = useContext(AppUpdateContext);

  return (
    <section className="no-songs-container welcome-library my-auto flex w-full shrink-0 flex-col items-center py-6 text-center">
      <div className="album-sleeve mb-8" aria-hidden>
        <span className="compact-disc" />
        <div className="album-jacket">
          <svg viewBox="0 0 160 160" fill="none" stroke="currentColor" strokeWidth="0.8">
            {Array.from({ length: 32 }, (_, i) => (
              <path
                key={i}
                d={`M-2 ${48 + i * 3} C60 ${-60 + i * 7} 90 ${198 - i * 5} 162 ${14 + i * 4}`}
              />
            ))}
          </svg>
        </div>
      </div>
      <h1 className="text-ink">{t('homePage.empty')}</h1>
      <p className="mt-3 max-w-[26rem] text-section text-ink-dim">{t('homePage.emptyHint')}</p>
      <Button
        label={t('foldersPage.addFolder')}
        iconName="create_new_folder"
        variant="primary"
        size="lg"
        className="!mr-0 mt-6"
        clickHandler={() =>
          changePromptMenuData(
            true,
            <AddMusicFoldersPrompt onSuccess={onImported} onFailure={(err) => console.error(err)} />
          )
        }
      />
    </section>
  );
};

export default LibraryWelcome;
