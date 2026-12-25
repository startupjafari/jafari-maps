import { PictureBar } from '../satellite/PictureBar';
import { WeatherBar } from './WeatherBar';

/** Whose time the map shows: that of the forecast and that of the picture stand apart and are never mixed. */
export default function TimesOnMap() {
  return (
    <div className="overs">
      <WeatherBar />
      <PictureBar />
    </div>
  );
}
