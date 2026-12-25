import { PictureBar } from '../satellite/PictureBar';
import { AnalyticsBar } from '../analytics/AnalyticsBar';
import { WeatherBar } from './WeatherBar';
import { WindOnMap } from './WindOnMap';

/** Whose time the map shows: that of the forecast and that of the picture stand apart and are never mixed. */
export default function TimesOnMap() {
  return (
    <div className="overs">
      <WeatherBar />
      <PictureBar />
      <AnalyticsBar />
      <WindOnMap />
    </div>
  );
}
