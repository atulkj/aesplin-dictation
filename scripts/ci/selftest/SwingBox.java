// The Java program that the self-test pastes into, as some EMRs are: a window
// with a text area. 25 times a second it reads swing-plan.txt ("clear before":
// a number that changes when it must empty itself, and how many ms late it is
// to answer Ctrl+V) and writes what it holds to swing.json.
import java.awt.event.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import javax.swing.*;

public class SwingBox {
    static String cleared = "0";
    static long before = 0;

    public static void main(String[] args) {
        Path folder = Paths.get(args[0]);
        SwingUtilities.invokeLater(() -> {
            JFrame frame = new JFrame("Self-test java");
            JTextArea area = new JTextArea();
            area.setLineWrap(true);
            area.setFont(area.getFont().deriveFont(20f));
            frame.add(new JScrollPane(area));
            frame.setBounds(60, 60, 520, 340);
            frame.setDefaultCloseOperation(JFrame.EXIT_ON_CLOSE);
            frame.setVisible(true);
            area.addKeyListener(new KeyAdapter() {
                @Override public void keyPressed(KeyEvent e) {
                    if (e.isControlDown() && e.getKeyCode() == KeyEvent.VK_V) {
                        try { Thread.sleep(before); } catch (InterruptedException ignored) { }
                    }
                }
            });
            new javax.swing.Timer(40, e -> {
                try {
                    Path plan = folder.resolve("swing-plan.txt");
                    if (Files.exists(plan)) {
                        String[] parts = Files.readString(plan).trim().split(" ");
                        before = Long.parseLong(parts[1]);
                        if (!parts[0].equals(cleared)) {
                            area.setText("");
                            area.requestFocusInWindow();
                            cleared = parts[0];
                        }
                    }
                    String text = area.getText().replace("\\", "\\\\").replace("\"", "\\\"")
                        .replace("\n", "\\n").replace("\r", "\\r");
                    String json = "{\"text\":\"" + text + "\",\"focused\":" + area.isFocusOwner()
                        + ",\"cleared\":" + cleared + "}";
                    Files.write(folder.resolve("swing.json"), json.getBytes(StandardCharsets.UTF_8));
                } catch (Exception problem) {
                    System.out.println(problem);
                }
            }).start();
        });
    }
}
