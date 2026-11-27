using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using Microsoft.Win32;

namespace WindowTranscriber;

public partial class MainWindow : Window
{
    private CancellationTokenSource? active;
    private bool closing;
    private string model = Path.Combine(AppContext.BaseDirectory, "models", "ggml-base.bin");

    public MainWindow()
    {
        InitializeComponent();
        Loaded += (_, _) => RefreshTargets();
    }

    private void RefreshClick(object sender, RoutedEventArgs e) => RefreshTargets();

    private void RefreshTargets()
    {
        Targets.ItemsSource = null;
        try
        {
            var windows = WindowTarget.List();
            Targets.ItemsSource = windows;
            Status.Text = windows.Count == 0 ? "No windows available. Open an app and refresh." : "Choose the app that plays the Spanish audio.";
        }
        catch (Win32Exception ex) { Status.Text = $"Cannot list windows: {ex.Message}"; }
    }

    private void TargetChanged(object sender, SelectionChangedEventArgs e) =>
        Start.IsEnabled = active is null && Targets.SelectedItem is WindowTarget;

    private async void StartClick(object sender, RoutedEventArgs e)
    {
        if (active is not null || Targets.SelectedItem is not WindowTarget target) return;
        if (!File.Exists(model))
        {
            var picker = new OpenFileDialog { Title = "Choose a multilingual whisper.cpp GGML model", Filter = "Whisper model (*.bin)|*.bin" };
            if (picker.ShowDialog(this) != true) { Status.Text = "No model selected. Capture did not start."; return; }
            model = picker.FileName;
        }
        using var session = new CancellationTokenSource();
        active = session;
        Targets.IsEnabled = Refresh.IsEnabled = Start.IsEnabled = false;
        Stop.IsEnabled = true;
        Status.Text = "Loading the model and opening app audio...";
        try
        {
            await Task.Run(() => Transcription.Run(target, model, session.Token,
                () => Dispatcher.Invoke(() =>
                {
                    Transcript.Clear();
                    if (!session.IsCancellationRequested) Status.Text = "Listening for Spanish speech...";
                }),
                text => Dispatcher.Invoke(() => Append(text))));
            Status.Text = "Stopped. You can still copy the transcript.";
        }
        catch (Exception ex)
        {
            Status.Text = $"Cannot continue: {ex.GetBaseException().Message}";
        }
        finally
        {
            active = null;
            Stop.IsEnabled = false;
            Targets.IsEnabled = Refresh.IsEnabled = true;
            Start.IsEnabled = Targets.SelectedItem is WindowTarget;
            if (closing) Close();
        }
    }

    private void Append(string text)
    {
        int start = Transcript.SelectionStart, length = Transcript.SelectionLength;
        bool follow = length == 0 && Transcript.VerticalOffset >= Transcript.ExtentHeight - Transcript.ViewportHeight - 1;
        Transcript.AppendText((Transcript.Text.Length == 0 ? "" : Environment.NewLine) + text);
        Transcript.Select(start, length);
        if (follow) Transcript.ScrollToEnd();
    }

    private void StopClick(object sender, RoutedEventArgs e) => RequestStop();
    private void RequestStop()
    {
        Stop.IsEnabled = false;
        Status.Text = "Stopping capture and finishing buffered speech...";
        active?.Cancel();
    }

    protected override void OnClosing(CancelEventArgs e)
    {
        if (active is not null) { closing = true; e.Cancel = true; RequestStop(); }
        base.OnClosing(e);
    }

    private void CopySelection(object sender, RoutedEventArgs e) => Copy(Transcript.SelectedText);
    private void CopyAll(object sender, RoutedEventArgs e) => Copy(Transcript.Text);
    private void Copy(string text)
    {
        if (text.Length == 0) return;
        try { Clipboard.SetText(text); }
        catch (ExternalException ex) { MessageBox.Show(this, ex.Message, "Cannot copy to clipboard"); }
    }
}
